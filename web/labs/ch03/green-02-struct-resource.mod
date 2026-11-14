# Browser edition of the book lab: prints actual results.
# Typecheck the Point vocabulary; this example does not construct a Point value.
# Native fixture: docs/book/labs/ch03/green-02-struct-resource.mod
# Expected output is pinned in the adjacent .stdout file.
module Structs;
import platform/linux { platform.io.log };

struct Point
  x : i32
  y : i32
end;

: pass ( Point -- Point ) ;

: main ( -- i64 )
  "pass ( Point -- Point ): typechecked\n" platform.io.log
  "Point fields: x: i32, y: i32 (no struct literal is constructed)\n" platform.io.log
  0 ;
export { main };
end;
