# Emails

A site needs emails for forgotten passwords, and a program that works at night for saying what
went wrong. The host, the name and the password are those that an email program asks for too:

```flowt
use email
use input

password = setting "MAIL_PASSWORD" otherwise fail "Set MAIL_PASSWORD first."
server = MailServer(host: "smtp.farm.ca:587", name: "farm@farm.ca", password: give password)
email = Email(
    sender: "Farm <farm@farm.ca>",
    receivers: ["Henry <henry@example.com>"],
    subject: "Your eggs are ready",
    body: "Hello Henry,\n\nthere are twelve of them.",
)
send_email email by server otherwise fail
```

The password belongs into a setting, and never into the code.

If all went well, the server has the email. If not, the reason says why:

```sh
smtp.farm.ca:587 doesn't take this name and password.
smtp.farm.ca:587 doesn't take emails for hen@example.com: 550 There is nobody with that name.
```

An email only goes out over a safe connection, so nobody on the way can read the password.

This is new. It was tried with servers made for testing, and not yet with one of a real
provider. If yours doesn't take an email that it should, please
[tell us](https://github.com/ahutlet/flowt/issues) what the reason said, without the password.

## More than text

```flowt
use email
use files

invoice = file_bytes of "invoice.pdf" otherwise fail
email = Email(
    sender: "farm@farm.ca",
    receivers: ["henry@example.com"],
    subject: "Invoice",
    body: "The invoice is in the file.",
    html: "<p>The invoice is in the <b>file</b>.</p>",
    files: [Attachment(name: "invoice.pdf", kind: "application/pdf", bytes: give invoice)],
)
```

`hidden` has receivers that the others don't see, and `answers_to` is the address for an answer.
Email programs that can't show the HTML show the text. The HTML can come from a file with
[page_from](/learn/pages).

## From a site

An email takes about a second, and a visitor shouldn't wait for it. So a site puts its emails
into a table of its database, and sends them [beside the site](/learn/online).
