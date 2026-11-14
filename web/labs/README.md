These are browser editions of the book's executable green labs. They print
computed results instead of native test-harness markers. The native fixtures
under `docs/book/labs/` retain their own source and workflow.

Each `.mod` has an adjacent `.stdout` file specifying its expected console
output. The examples pack appends `console.tyu` inside the module to provide
decimal and boolean formatting through the existing output channel. This
formats values produced by the program; the UI never substitutes expected
answers for actual output.

The stack-shape edition uses a countdown of 100 to fit the browser's call-depth
limit. Struct and borrow vocabulary examples explicitly say what was
typechecked and which values are not constructed.
