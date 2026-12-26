//! Wired network through the module's W6300 (SPI0 at 38.4 MHz, MACRAW mode) and embassy-net,
//! with DHCP. The W6300 passes every frame up; the switch's IGMP snooping keeps out multicast
//! groups we have not joined.

use embassy_executor::Spawner;
use embassy_net::{Config, Stack, StackResources};
use embassy_net_wiznet::chip::W6300;
use embassy_net_wiznet::{Device, Runner, State};
use embassy_rp::gpio::{Input, Level, Output, Pull};
use embassy_rp::peripherals::{DMA_CH4, DMA_CH5, PIN_16, PIN_17, PIN_18, PIN_19, PIN_20, PIN_21, SPI0};
use embassy_rp::spi::{self, Async, Spi};
use embassy_rp::Peri;
use embassy_time::{with_timeout, Duration, Timer};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::mutex::Mutex;
use embedded_hal_async::spi::{ErrorKind, ErrorType, Operation, SpiBus, SpiDevice};
use static_cell::{ConstStaticCell, StaticCell};

use crate::board::{self, Irqs};
use crate::say;

/// Held during every transfer to the network chip, and by whoever writes the flash.
///
/// DMA stalls for a moment while the flash is written. The SPI can then lose a received byte,
/// and the transfer would wait for that byte for ever (seen on the board, 2026-12-25).
pub static SPI_QUIET: Mutex<CriticalSectionRawMutex, ()> = Mutex::new(());

/// The network chip on its SPI, with a time limit on each transfer in case a byte is lost anyway.
pub struct NetSpi {
    spi: Spi<'static, SPI0, Async>,
    cs: Output<'static>,
}

/// Longer than the longest transfer (8 KB, 1.7 ms), and well inside the 12 ms of audio in reserve.
/// About two transfers a minute never end while the HTTP API is in use (2026-12-26, cause not
/// known; giving the DMA priority on the bus did not help). At 20 ms each was a gap in the audio.
const TRANSFER_LIMIT: Duration = Duration::from_millis(4);

/// Transfers given up since the start.
pub static STUCK: portable_atomic::AtomicU32 = portable_atomic::AtomicU32::new(0);

impl ErrorType for NetSpi {
    type Error = ErrorKind;
}

impl SpiDevice for NetSpi {
    async fn transaction(&mut self, ops: &mut [Operation<'_, u8>]) -> Result<(), ErrorKind> {
        let _quiet = SPI_QUIET.lock().await;
        self.cs.set_low();
        let spi = &mut self.spi;
        let r = with_timeout(TRANSFER_LIMIT, async {
            for op in ops {
                match op {
                    Operation::Read(b) => SpiBus::read(spi, b).await,
                    Operation::Write(b) => SpiBus::write(spi, b).await,
                    Operation::Transfer(r, w) => SpiBus::transfer(spi, r, w).await,
                    Operation::TransferInPlace(b) => SpiBus::transfer_in_place(spi, b).await,
                    Operation::DelayNs(ns) => {
                        Timer::after_nanos(*ns as u64).await;
                        Ok(())
                    }
                }
                .map_err(|_| ErrorKind::Other)?;
            }
            SpiBus::flush(spi).await.map_err(|_| ErrorKind::Other)
        })
        .await;
        self.cs.set_high();
        match r {
            Ok(r) => r,
            Err(_) => {
                STUCK.fetch_add(1, portable_atomic::Ordering::Relaxed);
                say!("network chip: a transfer got stuck and was given up");
                Err(ErrorKind::Overrun)
            }
        }
    }
}

pub struct NetPins {
    pub spi: Peri<'static, SPI0>,
    pub miso: Peri<'static, PIN_16>,
    pub cs: Peri<'static, PIN_17>,
    pub sck: Peri<'static, PIN_18>,
    pub mosi: Peri<'static, PIN_19>,
    pub rst: Peri<'static, PIN_20>,
    pub int: Peri<'static, PIN_21>,
    pub dma_tx: Peri<'static, DMA_CH4>,
    pub dma_rx: Peri<'static, DMA_CH5>,
}

type SpiDev = NetSpi;
type EthRunner = Runner<'static, W6300, SpiDev, Input<'static>, Output<'static>>;

#[embassy_executor::task]
async fn eth_task(runner: EthRunner) -> ! {
    runner.run().await
}

#[embassy_executor::task]
async fn net_task(mut runner: embassy_net::Runner<'static, Device<'static>>) -> ! {
    runner.run().await
}

/// 153.6 MHz / 4. The other choice the SPI divider allows is 76.8 MHz (/ 2).
pub const SPI_HZ: u32 = 38_400_000;
pub const SPI_HZ_FAST: u32 = 76_800_000;

/// Start the network. Returns once the stack exists; use `wait_config_up` for DHCP.
pub async fn start(spawner: &Spawner, p: NetPins, sockets_hint: &str, spi_hz: u32) -> Stack<'static> {
    let mut cfg = spi::Config::default();
    cfg.frequency = spi_hz;
    let spi = Spi::new(p.spi, p.sck, p.mosi, p.miso, p.dma_tx, p.dma_rx, Irqs, cfg);
    let cs = Output::new(p.cs, Level::High);
    let int = Input::new(p.int, Pull::Up);
    let rst = Output::new(p.rst, Level::High);

    let mac = board::mac_address();
    static STATE: ConstStaticCell<State<16, 4>> = ConstStaticCell::new(State::new());
    let state = STATE.take();
    let (device, runner) = match embassy_net_wiznet::new(
        mac,
        state,
        NetSpi { spi, cs },
        int,
        rst,
    )
    .await
    {
        Ok(x) => x,
        Err(_) => {
            say!("network chip (W6300) did not answer");
            loop {
                embassy_time::Timer::after_secs(3600).await;
            }
        }
    };
    spawner.spawn(eth_task(runner).unwrap());

    say!(
        "network chip up, SPI {} MHz, MAC {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x} ({})",
        spi_hz as f32 / 1e6, mac[0], mac[1], mac[2], mac[3], mac[4], mac[5], sockets_hint
    );

    let dhcp = embassy_net::DhcpConfig::default();
    static RESOURCES: StaticCell<StackResources<16>> = StaticCell::new();
    let (stack, runner) = embassy_net::new(
        device,
        Config::dhcpv4(dhcp),
        RESOURCES.init(StackResources::new()),
        board::chip_id() ^ 0x5eed,
    );
    spawner.spawn(net_task(runner).unwrap());
    stack
}

/// Wait for DHCP and print the address.
pub async fn wait_ip(stack: Stack<'static>) -> embassy_net::Ipv4Address {
    stack.wait_config_up().await;
    let cfg = stack.config_v4().unwrap();
    say!("IP address {} (gateway {:?})", cfg.address.address(), cfg.gateway);
    cfg.address.address()
}
