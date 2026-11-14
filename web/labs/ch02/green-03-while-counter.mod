# Browser edition of the book lab: prints actual results.
# Run a while loop from zero to the supplied limit and print its result.
# Native fixture: docs/book/labs/ch02/green-03-while-counter.mod
# Expected output is pinned in the adjacent .stdout file.
module CountUp;
import platform/linux { platform.io.log };

: count-up ( i64 -- i64 )
  => limit
  0
  [ dup limit < ] [ 1 + ] while ;

: main ( -- i64 )
  "count-up = " platform.io.log 10 count-up number
  0 ;

export { main };
end;
