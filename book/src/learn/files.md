# Input and files

## Asking a person

```flowt
use input

name = answer to "What is your name? " otherwise "nobody"
print "Hello {name}!"
while true
    line = next_line otherwise break
    number = Int from line otherwise
        print "{problem}"
        continue
    print "Twice that is {number * 2}."
```

`answer to` shows a question and waits for a line. `next_line` waits without a
question. Both give nothing at the end of the input. What stands after the file name in
`flowt run program.flowt a b` is in the list `arguments`.

A password never belongs into the code. `setting "FARM_PASSWORD"` reads it from outside, where
`FARM_PASSWORD=secret flowt run program.flowt` puts it.

## Files

```flowt
use files
use text

save "Bella,5\nRosa,7" to "eggs.txt" otherwise fail
page = contents of "eggs.txt" otherwise fail
total = 0
for line in lines of page
    fields = parts of line by ","
    total = total + (Int from fields[1] otherwise 0)
print "{total} eggs"
append "\nAda,2" to "eggs.txt" otherwise fail
print is_file at "eggs.txt"
```

```text
12 eggs
true
```

Each of these can fail, because a file may be missing or the disk full. The `otherwise`
says what happens then.

A program that brings files of its own finds them with `program_folder`, wherever it is
started from: `contents of "{program_folder}/names.txt"`.

## Files that aren't text

A picture or a sound is a list of bytes, which are numbers from 0 to 255:

```flowt
use files

data: List of UInt8 = [71, 73, 70]
save_bytes data to "start.gif" otherwise fail
print file_bytes of "start.gif" otherwise fail
```

```text
[71, 73, 70]
```

## Keeping things

The shortest way to keep a list of things until the next time is a file with
[JSON](/learn/json), which `json_of` writes and `read_json` reads. For much data, or for a site
where several people change things, there are [databases](/learn/database).

The [library page](/reference/library#files) has everything about files, folders, the
clock and random numbers.
