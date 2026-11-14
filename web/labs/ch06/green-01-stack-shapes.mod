# Browser edition of the book lab: prints actual results.
# Exercise balanced stack shapes and print a recursive countdown result. The browser uses depth 100.
# Native fixture: docs/book/labs/ch06/green-01-stack-shapes.mod
# Expected output is pinned in the adjacent .stdout file.
module Shapes;
import platform/linux { platform.io.log };

: peak-10 ( -- )
  1 2 3 4 5 6 7 8 9 10
  drop drop drop drop drop
  drop drop drop drop drop ;

: symmetric-branch ( -- )
  true
  [ 1 2 3 4 5 drop drop drop drop drop ]
  [ 6 7 8 9 10 drop drop drop drop drop ]
  if ;

: loop-temp ( -- )
  1 [ dup 0 > ] [ 1 - ] while drop ;

: countdown ( i64 -- i64 )
  dup 0 <= [ ] [ 1 - countdown ] if ;

: main ( -- i64 )
  peak-10
  "peak-10: returned with an empty stack\n" platform.io.log
  symmetric-branch
  "symmetric-branch: returned with an empty stack\n" platform.io.log
  loop-temp
  "loop-temp: returned with an empty stack\n" platform.io.log
  "countdown(100) = " platform.io.log 100 countdown number
  0 ;
export { main };
end;
