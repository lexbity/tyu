# Browser edition of the book lab: prints actual results.
# Typecheck two sequential borrows; this vocabulary example does not construct an array.
# Native fixture: docs/book/labs/ch07/green-03-sequential-borrows.mod
# Expected output is pinned in the adjacent .stdout file.
module Sequential;
import platform/linux { platform.io.log };

: reborrow ( i64'4 -- i64'4 )
  &[ drop ] &[ drop ] ;

: main ( -- i64 )
  "reborrow ( i64'4 -- i64'4 ): typechecked\n" platform.io.log
  "Two sequential borrow blocks accepted (no array value is constructed)\n" platform.io.log
  0 ;
export { main };
end;
