# Browser edition of the book lab: prints actual results.
# Print the results of arithmetic and comparison expressions.
# Native fixture: docs/book/labs/ch02/green-01-arithmetic-check.mod
# Expected output is pinned in the adjacent .stdout file.
module ArithmeticCheck;
import platform/linux { platform.io.log };

: main ( -- i64 )
  "2 + 3 = " platform.io.log 2 3 + number
  "10 - 3 = " platform.io.log 10 3 - number
  "4 * 5 = " platform.io.log 4 5 * number
  "3 < 5 = " platform.io.log 3 5 < boolean
  "7 > 2 = " platform.io.log 7 2 > boolean
  0 ;

export { main };
end;
