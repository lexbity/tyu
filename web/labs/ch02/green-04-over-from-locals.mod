# Browser edition of the book lab: prints actual results.
# Build over from locals and print all three stack values it returns.
# Native fixture: docs/book/labs/ch02/green-04-over-from-locals.mod
# Expected output is pinned in the adjacent .stdout file.
module Over;
import platform/linux { platform.io.log };

: over ( i64 i64 -- i64 i64 i64 )
  => b => a
  a b a ;

: main ( -- i64 )
  1 2 over => a => b => c
  "1 2 over = " platform.io.log c print-i64 " " platform.io.log b print-i64 " " platform.io.log a number
  7 8 over => x => y => z
  "7 8 over = " platform.io.log z print-i64 " " platform.io.log y print-i64 " " platform.io.log x number
  0 ;

export { main };
end;
