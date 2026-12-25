# Options

A program for the terminal often has options, such as `--port 9000`. Write a thing with a field
for each of them, and what it is without the option:

```flowt
use input
use options

thing Settings
    port: Int = 8080
    folder: Text = "public"
    is_quiet: Bool = false
    words: List of Text = []

settings = Settings()
read_options arguments into changing settings otherwise fail problem
print "Port {settings.port}, folder {settings.folder}"
```

```text
Port 8080, folder public
```

With `flowt run site.flowt --port 9000 --quiet hens.txt` it is port 9000.

`is_quiet` is `--quiet`, and `words` gets what comes without an option, here `hens.txt`.

Somebody who writes something wrong gets an answer that helps:

```sh
$ flowt run site.flowt --port hen
--port needs a number, and "hen" isn't one.
$ flowt run site.flowt --prot 9000
There is no option --prot. There are --port, --folder and --quiet.
```

For `--help`, `options_text of Settings()` gives a line for each option.
