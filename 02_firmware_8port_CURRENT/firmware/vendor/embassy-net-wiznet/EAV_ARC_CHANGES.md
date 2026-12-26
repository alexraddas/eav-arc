embassy-net-wiznet 0.3.0 from crates.io (MIT/Apache-2.0), changed for the 8-port ARC board. Every
change is marked "EAV ARC change" in the source:

- W6300 receive buffer 32 KB instead of 4 KB. 4 KB overflows during a flash write.
- Waits until the chip has taken a command before sending the next, as WIZnet's own header asks.
  A precaution: no failure was traced to this.
- Checks for waiting frames twice a second even without an interrupt, and starts the raw socket
  again if a frame length makes no sense.
- Reads all waiting frames in one transfer (up to 8 KB) instead of about ten small transfers per
  frame. Bursts of other traffic used to fill the 32 KB and disturb the audio streams.
- Counts frames and the most bytes seen waiting (`FRAMES_IN`, `BACKLOG`), shown by `status`.
