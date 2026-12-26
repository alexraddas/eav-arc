# Changes to embassy-rp 0.10.0

Marked "EAV ARC change" in the source.

1. `src/multicore.rs`: the interrupt handlers `SIO_IRQ_PROC1` (RP2040)
and `SIO_IRQ_FIFO` (RP2350) run from RAM. Core 1 waits inside them while core 0 writes the flash. As
released they are in flash, which cannot be read during a write.
2. `src/multicore.rs`: with `executor-interrupt`, the FIFO interrupt is no longer enabled on core 0, where it
   could take core 1's reply to a pause request.
3. `src/flash.rs`: flash operations leave a step number in watchdog scratch register 0, which survives a
   restart (1 asking core 1 to pause, 2 paused, 3 flash operation, 4 done, 5 core 1 running again).
