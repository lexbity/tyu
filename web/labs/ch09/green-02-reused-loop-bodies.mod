# Browser edition of the book lab: prints actual results.
# Run two loops using the same tick body and print both final values.
# Native fixture: docs/book/labs/ch09/green-02-reused-loop-bodies.mod
# Expected output is pinned in the adjacent .stdout file.
module ReusedBodies;
import platform/linux { platform.io.log };

: tick ( i64 -- i64 ) 1 - ;

: two-loops ( i64 i64 -- i64 i64 )
  => b => a
  a [ dup 0 > ] [ tick ] while
  b [ dup 10 > ] [ tick ] while ;

: main ( -- i64 )
  3 12 two-loops => y => x
  "two-loops(3, 12) = " platform.io.log
  x print-i64 " " platform.io.log y number
  0 ;
export { main };
end;
