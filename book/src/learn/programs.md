# Other programs

Flowt can start any program on your computer, and read what it says:

```flowt
use programs

done = run_program "echo" with ["Hello", "hens"] otherwise fail
print done.output
print done.status
```

```text
Hello hens

0
```

A `status` of 0 means that all went well. If something went wrong, `done.errors` mostly says
what. `run_program` itself only fails if there is no such program.

A `Program` can say more: what the other one gets to read, where it works, and when to stop
it if it is still busy.

```flowt
use programs

list = finished of Program(name: "sort", input: "hen\ncow\n", seconds: 10.0) otherwise fail
print list.output
```

```text
cow
hen

```

Every word goes to the program as it is. Nothing like `*` or `;` means anything in it, also
if a stranger wrote it.
