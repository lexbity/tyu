# Browser edition of the book lab: prints actual results.
# Print values accepted by a two-sided needs contract. An out-of-range input traps.
# Native fixture: docs/book/labs/ch04/green-01-two-sided-range.mod
# Expected output is pinned in the adjacent .stdout file.
module Range;
import platform/linux { platform.io.log };

: set-range ( i64 -- i64 )
  needs [ dup 0 >= [ dup 100 <= ] [ false ] if ]
  as i64 ;

: main ( -- i64 )
  "set-range(0) = " platform.io.log 0 set-range number
  "set-range(50) = " platform.io.log 50 set-range number
  "set-range(100) = " platform.io.log 100 set-range number
  0 ;
export { main };
end;
