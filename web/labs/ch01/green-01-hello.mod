# Browser edition of the book lab: prints actual results.
# Print a greeting through platform.io.log.
# Native fixture: docs/book/labs/ch01/green-01-hello.mod
# Expected output is pinned in the adjacent .stdout file.
module Hello;
import platform/linux { platform.io.log };

: main ( -- i64 )
  "assembling in tyu\n" platform.io.log
  0 ;

export { main };
end;
