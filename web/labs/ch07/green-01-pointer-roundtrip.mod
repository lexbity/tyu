# Browser edition of the book lab: prints actual results.
# Print the value loaded through a pointer after storing into its region.
# Native fixture: docs/book/labs/ch07/green-01-pointer-roundtrip.mod
# Expected output is pinned in the adjacent .stdout file.
module Pointers;
import platform/linux { platform.io.log };
import platform/mem;

: main ( -- i64 )
  64 as usize platform.mem.region-create
  dup 16 as usize platform.mem.region-alloc
  dup 42 as i64 !i64
  "stored = 42, loaded = " platform.io.log
  dup @i64 number
  drop
  platform.mem.region-destroy
  0 ;
export { main };
end;
