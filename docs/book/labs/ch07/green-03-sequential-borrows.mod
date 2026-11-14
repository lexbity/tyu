# labs/ch07/green-03-sequential-borrows.mod — Lab 7.3 (green)
# One borrow at a time is always fine: two sequential borrow blocks over
# the same array, each closed before the next opens.
# Expected: prints the demonstration, then S on completion; exit 0, no F.
module Sequential;
import platform/linux { platform.io.log };

: reborrow ( i64'4 -- i64'4 )
  &[ drop ] &[ drop ] ;

: main ( -- i64 )
  "Typechecked reborrow: two sequential borrow blocks; no array value is constructed\n" platform.io.log
  "S\n" platform.io.log 0 ;
export { main };
end;
