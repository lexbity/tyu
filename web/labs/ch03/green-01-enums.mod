# Browser edition of the book lab: prints actual results.
# Print the declared numeric values of two distinct State variants.
# Native fixture: docs/book/labs/ch03/green-01-enums.mod
# Expected output is pinned in the adjacent .stdout file.
module Enums;
import platform/linux { platform.io.log };

enum State : u8
  Idle = 0x00
  Run  = 0x01
end;

: announce ( State -- ) drop ;

: main ( -- i64 )
  "State.Run = " platform.io.log State.Run as u8 as i64 number
  "State.Idle = " platform.io.log State.Idle as u8 as i64 number
  State.Run announce
  State.Idle announce
  0 ;
export { main };
end;
