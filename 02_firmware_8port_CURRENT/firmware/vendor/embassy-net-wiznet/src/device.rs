use core::marker::PhantomData;

use embedded_hal_async::spi::SpiDevice;

use crate::chip::Chip;

/// EAV ARC change: most bytes seen waiting in the chip, and frames read, since last cleared.
pub static BACKLOG: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// EAV ARC change: frames read from the chip.
pub static FRAMES_IN: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

#[repr(u8)]
enum Command {
    Open = 0x01,
    Close = 0x10,
    Send = 0x20,
    Receive = 0x40,
}

#[repr(u8)]
enum Interrupt {
    Receive = 0b00100_u8,
}

/// EAV ARC change: how much is read from the chip at once.
const BULK: usize = 8192;

/// EAV ARC change: frames read from the chip in one transfer, each with its length in front.
pub(crate) struct Bulk {
    data: [u8; BULK],
    len: usize,
    at: usize,
    ptr: u16,
    lost: bool,
}

impl Bulk {
    pub const fn new() -> Self {
        Self { data: [0; BULK], len: 0, at: 0, ptr: 0, lost: false }
    }

    /// The next whole frame that fits in `max` bytes.
    pub fn next_frame(&mut self, max: usize) -> Option<&[u8]> {
        if self.lost || self.at + 2 > self.len {
            return None;
        }
        let n = u16::from_be_bytes([self.data[self.at], self.data[self.at + 1]]) as usize;
        if n < 2 + 14 || n - 2 > max {
            self.lost = true;
            return None;
        }
        if self.at + n > self.len {
            return None; // the rest of it comes with the next transfer
        }
        let f = &self.data[self.at + 2..self.at + n];
        self.at += n;
        FRAMES_IN.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        Some(f)
    }
}

/// Wiznet chip in MACRAW mode
#[derive(Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub(crate) struct WiznetDevice<C, SPI> {
    spi: SPI,
    _phantom: PhantomData<C>,
}

/// Error type when initializing a new Wiznet device
pub enum InitError<SE> {
    /// Error occurred when sending or receiving SPI data
    SpiError(SE),
    /// The chip returned a version that isn't expected or supported
    InvalidChipVersion {
        /// The version that is supported
        expected: u8,
        /// The version that was returned by the chip
        actual: u8,
    },
}

impl<SE> From<SE> for InitError<SE> {
    fn from(e: SE) -> Self {
        InitError::SpiError(e)
    }
}

impl<SE> core::fmt::Debug for InitError<SE>
where
    SE: core::fmt::Debug,
{
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            InitError::SpiError(e) => write!(f, "SpiError({:?})", e),
            InitError::InvalidChipVersion { expected, actual } => {
                write!(f, "InvalidChipVersion {{ expected: {}, actual: {} }}", expected, actual)
            }
        }
    }
}

#[cfg(feature = "defmt")]
impl<SE> defmt::Format for InitError<SE>
where
    SE: defmt::Format,
{
    fn format(&self, f: defmt::Formatter) {
        match self {
            InitError::SpiError(e) => defmt::write!(f, "SpiError({})", e),
            InitError::InvalidChipVersion { expected, actual } => {
                defmt::write!(f, "InvalidChipVersion {{ expected: {}, actual: {} }}", expected, actual)
            }
        }
    }
}

impl<C: Chip, SPI: SpiDevice> WiznetDevice<C, SPI> {
    /// Create and initialize the driver
    pub async fn new(spi: SPI, mac_addr: [u8; 6]) -> Result<Self, InitError<SPI::Error>> {
        let mut this = Self {
            spi,
            _phantom: PhantomData,
        };

        // Reset device
        this.bus_write(C::COMMON_MODE, &[0x80]).await?;

        // Check the version of the chip
        let mut version = [0];
        this.bus_read(C::COMMON_VERSION, &mut version).await?;
        if version[0] != C::CHIP_VERSION {
            #[cfg(feature = "defmt")]
            defmt::error!("invalid chip version: {} (expected {})", version[0], C::CHIP_VERSION);
            return Err(InitError::InvalidChipVersion {
                actual: version[0],
                expected: C::CHIP_VERSION,
            });
        }

        // Enable interrupt pin
        this.bus_write(C::COMMON_SOCKET_INTR, &[0x01]).await?;
        // Enable receive interrupt
        this.bus_write(C::SOCKET_INTR_MASK, &[Interrupt::Receive as u8]).await?;

        // Set MAC address
        this.bus_write(C::COMMON_MAC, &mac_addr).await?;

        // Set the raw socket RX/TX buffer sizes.
        let buf_kbs = (C::BUF_SIZE / 1024) as u8;
        this.bus_write(C::SOCKET_TXBUF_SIZE, &[buf_kbs]).await?;
        C::free_other_sockets(&mut this.spi).await?;
        this.bus_write(C::SOCKET_RXBUF_SIZE, &[C::RX_KB]).await?;

        // MACRAW mode with MAC filtering.
        this.bus_write(C::SOCKET_MODE, &[C::SOCKET_MODE_VALUE]).await?;
        this.command(Command::Open).await?;

        Ok(this)
    }

    async fn bus_read(&mut self, address: C::Address, data: &mut [u8]) -> Result<(), SPI::Error> {
        C::bus_read(&mut self.spi, address, data).await
    }

    async fn bus_write(&mut self, address: C::Address, data: &[u8]) -> Result<(), SPI::Error> {
        C::bus_write(&mut self.spi, address, data).await
    }

    async fn reset_interrupt(&mut self, code: Interrupt) -> Result<(), SPI::Error> {
        let data = [code as u8];
        self.bus_write(C::SOCKET_INTR_CLR, &data).await
    }

    async fn get_tx_write_ptr(&mut self) -> Result<u16, SPI::Error> {
        let mut data = [0u8; 2];
        self.bus_read(C::SOCKET_TX_DATA_WRITE_PTR, &mut data).await?;
        Ok(u16::from_be_bytes(data))
    }

    async fn set_tx_write_ptr(&mut self, ptr: u16) -> Result<(), SPI::Error> {
        let data = ptr.to_be_bytes();
        self.bus_write(C::SOCKET_TX_DATA_WRITE_PTR, &data).await
    }

    async fn get_rx_read_ptr(&mut self) -> Result<u16, SPI::Error> {
        let mut data = [0u8; 2];
        self.bus_read(C::SOCKET_RX_DATA_READ_PTR, &mut data).await?;
        Ok(u16::from_be_bytes(data))
    }

    async fn set_rx_read_ptr(&mut self, ptr: u16) -> Result<(), SPI::Error> {
        let data = ptr.to_be_bytes();
        self.bus_write(C::SOCKET_RX_DATA_READ_PTR, &data).await
    }

    async fn command(&mut self, command: Command) -> Result<(), SPI::Error> {
        let data = [command as u8];
        self.bus_write(C::SOCKET_COMMAND, &data).await?;
        // EAV ARC change: the chip clears the register when it has taken the command, and ignores
        // another one before that.
        for _ in 0..1000 {
            let mut busy = [0u8];
            self.bus_read(C::SOCKET_COMMAND, &mut busy).await?;
            if busy[0] == 0 {
                break;
            }
        }
        Ok(())
    }

    /// EAV ARC change: start the raw socket again, dropping what is in its buffers.
    async fn reopen(&mut self) -> Result<(), SPI::Error> {
        self.command(Command::Close).await?;
        self.reset_interrupt(Interrupt::Receive).await?;
        self.bus_write(C::SOCKET_MODE, &[C::SOCKET_MODE_VALUE]).await?;
        self.command(Command::Open).await
    }

    async fn get_rx_size(&mut self) -> Result<u16, SPI::Error> {
        loop {
            // Wait until two sequential reads are equal
            let mut res0 = [0u8; 2];
            self.bus_read(C::SOCKET_RECVD_SIZE, &mut res0).await?;
            let mut res1 = [0u8; 2];
            self.bus_read(C::SOCKET_RECVD_SIZE, &mut res1).await?;
            if res0 == res1 {
                break Ok(u16::from_be_bytes(res0));
            }
        }
    }

    async fn get_tx_free_size(&mut self) -> Result<u16, SPI::Error> {
        let mut data = [0; 2];
        self.bus_read(C::SOCKET_TX_FREE_SIZE, &mut data).await?;
        Ok(u16::from_be_bytes(data))
    }

    /// Read bytes from the RX buffer.
    async fn read_bytes(&mut self, read_ptr: &mut u16, buffer: &mut [u8]) -> Result<(), SPI::Error> {
        if C::AUTO_WRAP {
            self.bus_read(C::rx_addr(*read_ptr), buffer).await?;
        } else {
            let addr = *read_ptr % C::BUF_SIZE;
            if addr as usize + buffer.len() <= C::BUF_SIZE as usize {
                self.bus_read(C::rx_addr(addr), buffer).await?;
            } else {
                let n = C::BUF_SIZE - addr;
                self.bus_read(C::rx_addr(addr), &mut buffer[..n as usize]).await?;
                self.bus_read(C::rx_addr(0), &mut buffer[n as usize..]).await?;
            }
        }

        *read_ptr = (*read_ptr).wrapping_add(buffer.len() as u16);

        Ok(())
    }

    /// EAV ARC change: read all that is waiting, up to a buffer full, in one transfer. Then
    /// `Bulk::next_frame` gives the frames and `finish` frees them in
    /// the chip. One by one, each frame took about ten transfers, and a burst of other traffic
    /// filled the chip's 32 KB. Returns false if nothing was waiting.
    pub async fn fetch(&mut self, bulk: &mut Bulk) -> Result<bool, SPI::Error> {
        // Before reading the size, so a frame that comes in between raises it again.
        self.reset_interrupt(Interrupt::Receive).await?;
        let size = self.get_rx_size().await? as usize;
        bulk.at = 0;
        bulk.len = 0;
        if size == 0 {
            return Ok(false);
        }
        BACKLOG.fetch_max(size as u32, core::sync::atomic::Ordering::Relaxed);
        let ptr = self.get_rx_read_ptr().await?;
        let n = size.min(BULK);
        let mut p = ptr;
        self.read_bytes(&mut p, &mut bulk.data[..n]).await?;
        bulk.ptr = ptr;
        bulk.len = n;
        bulk.lost = false;
        Ok(true)
    }

    /// EAV ARC change: free the frames taken from `bulk` in the chip.
    pub async fn finish(&mut self, bulk: &Bulk) -> Result<(), SPI::Error> {
        if bulk.lost || bulk.at == 0 {
            // A length that makes no sense: we lost our place in the buffer.
            return self.reopen().await;
        }
        self.set_rx_read_ptr(bulk.ptr.wrapping_add(bulk.at as u16)).await?;
        self.command(Command::Receive).await
    }

    /// Write an ethernet frame to the device. Returns number of bytes written
    pub async fn write_frame(&mut self, frame: &[u8]) -> Result<usize, SPI::Error> {
        while self.get_tx_free_size().await? < frame.len() as u16 {}
        let write_ptr = self.get_tx_write_ptr().await?;

        if C::AUTO_WRAP {
            self.bus_write(C::tx_addr(write_ptr), frame).await?;
        } else {
            let addr = write_ptr % C::BUF_SIZE;
            if addr as usize + frame.len() <= C::BUF_SIZE as usize {
                self.bus_write(C::tx_addr(addr), frame).await?;
            } else {
                let n = C::BUF_SIZE - addr;
                self.bus_write(C::tx_addr(addr), &frame[..n as usize]).await?;
                self.bus_write(C::tx_addr(0), &frame[n as usize..]).await?;
            }
        }

        self.set_tx_write_ptr(write_ptr.wrapping_add(frame.len() as u16))
            .await?;
        self.command(Command::Send).await?;
        Ok(frame.len())
    }

    pub async fn is_link_up(&mut self) -> bool {
        let mut link = [0];
        self.bus_read(C::COMMON_PHY_CFG, &mut link).await.ok();
        link[0] & 1 == 1
    }
}
