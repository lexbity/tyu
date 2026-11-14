# Browser edition of the book lab: prints actual results.
# Print a subtype round-trip and the true/false results of optional range conversions.
# Native fixture: docs/book/labs/ch03/green-03-subtypes.mod
# Expected output is pinned in the adjacent .stdout file.
module Subtypes;
import platform/linux { platform.io.log };

subtype Percent = i64 range 0 .. 100;

: take ( Percent -- ) drop ;

: main ( -- i64 )
  42 as Percent take
  "Percent round-trip = " platform.io.log 42 as Percent as i64 number
  "7 as? Percent = " platform.io.log 7 as? Percent swap drop boolean
  "150 as? Percent = " platform.io.log 150 as? Percent swap drop boolean
  0 ;
export { main };
end;
