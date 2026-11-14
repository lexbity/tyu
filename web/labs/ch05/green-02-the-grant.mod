# Browser edition of the book lab: prints actual results.
# Increment a resource under its lock and print the value read under the same capability.
# Native fixture: docs/book/labs/ch05/green-02-the-grant.mod
# Expected output is pinned in the adjacent .stdout file.
module Counter;
import platform/linux { platform.io.log };

resource Counter : i64;

: main ( -- i64 )
  Counter lock [ &!Counter @i64 1 + &!Counter swap !i64 ]
  Counter lock [ "Counter = " platform.io.log &!Counter @i64 number ]
  0 ;
export { main };
end;
