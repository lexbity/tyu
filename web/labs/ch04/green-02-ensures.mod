# Browser edition of the book lab: prints actual results.
# Print bump results after its ensures clause has checked the outputs.
# Native fixture: docs/book/labs/ch04/green-02-ensures.mod
# Expected output is pinned in the adjacent .stdout file.
module Bump;
import platform/linux { platform.io.log };

: bump ( i64 -- i64 )
  ensures [ dup 0 >= ]
  1 + ;

: main ( -- i64 )
  "bump(5) = " platform.io.log 5 bump number
  "bump(0) = " platform.io.log 0 bump number
  0 ;
export { main };
end;
