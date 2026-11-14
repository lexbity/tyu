# Browser edition of the book lab: prints actual results.
# Allocate a region, store a value, read it back, destroy the region and print the read value.
# Native fixture: docs/book/labs/ch05/green-01-alloc-effect.mod
# Expected output is pinned in the adjacent .stdout file.
module Grab;
import platform/linux { platform.io.log };
import platform/mem;

: grab ( -- i64 )
  performs {alloc}
  64 as usize platform.mem.region-create
  dup 16 as usize platform.mem.region-alloc
  dup 42 as i64 !i64
  dup @i64 => value
  drop
  platform.mem.region-destroy
  value ;

: main ( -- i64 )
  "allocated value = " platform.io.log grab number
  0 ;
export { main };
end;
