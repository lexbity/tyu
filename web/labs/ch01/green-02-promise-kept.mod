# Browser edition of the book lab: prints actual results.
# Call set-level with two values that satisfy its precondition.
# Native fixture: docs/book/labs/ch01/green-02-promise-kept.mod
# Expected output is pinned in the adjacent .stdout file.
module Level;
import platform/linux { platform.io.log };

: set-level ( i64 -- )
  needs [ dup 0 >= ]
  => level
  "level accepted\n" platform.io.log ;

: main ( -- i64 )
  42 set-level
  100 set-level
  0 ;

export { main };
end;
