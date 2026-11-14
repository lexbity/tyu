# labs/ch04/green-02-ensures.mod — Lab 4.2 (green)
# An ensures clause is checked after the body, against the outputs:
# bump promises its RESULT is zero or more.
# Expected: prints the demonstration, then S on completion; exit 0, no F.
module Bump;
import platform/linux { platform.io.log };

: bump ( i64 -- i64 )
  ensures [ dup 0 >= ]
  1 + ;

: check ( bool -- ) not [ "F\n" platform.io.log ] [ ] if ;

: main ( -- i64 )
  "Checking ensures: bump(5)=6 and bump(0)=1; both results are nonnegative\n" platform.io.log
  5 bump 6 == check
  0 bump 1 == check
  "S\n" platform.io.log 0 ;
export { main };
end;
