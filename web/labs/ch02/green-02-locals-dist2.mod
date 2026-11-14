# Browser edition of the book lab: prints actual results.
# Name coordinates with locals and print the squared distance between two points.
# Native fixture: docs/book/labs/ch02/green-02-locals-dist2.mod
# Expected output is pinned in the adjacent .stdout file.
module Dist2;
import platform/linux { platform.io.log };

: dist2 ( i64 i64 i64 i64 -- i64 )
  => y2 => x2 => y1 => x1
  x2 x1 - dup *
  y2 y1 - dup * + ;

: main ( -- i64 )
  "distance² = " platform.io.log 1 2 4 6 dist2 number
  0 ;

export { main };
end;
