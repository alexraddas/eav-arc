/* The bootloader (see ../boot) owns 0x10000000-0x1000FFFF, including the first 256 bytes that
   the RP2040 needs (BOOT2, empty here). Keep in step with PORT_LAYOUT in common/src/ota.rs. */
MEMORY {
    BOOT2 : ORIGIN = 0x10000000, LENGTH = 0x100
    FLASH : ORIGIN = 0x10010000, LENGTH = 256K
    RAM   : ORIGIN = 0x20000000, LENGTH = 264K
}
