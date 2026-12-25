# All errors

Every error has a code, the line, what is wrong, and mostly a `Fix:` that says what to
write. `flowt fix` does many of those by itself. The examples here are real: they come
from Flowt's own tests.

## How the code is written

### E0100

The file isn't UTF-8 text.

### E0101

A symbol Flowt doesn't use.

```text
E0101 habits_in_text.flowt line 9
    print "{!size}"
            ^
Flowt doesn't use ! here.
Fix: write "not".
```

### E0102

A tab outside text and comments.

### E0103

Wrong indentation.

```text
E0103 long_text_end_place.flowt line 5
            """
    ^^^^^^^^
The closing """ lines up with the line that its text starts on.
Fix: use 4 spaces.
```

### E0104

Text without a closing quote.

```text
E0104 long_text_not_closed.flowt line 3
        print """
              ^^^
This text has no closing """.
Fix: write """ on a line of its own below the text, after 4 spaces.
```

### E0105

A number written in a form Flowt doesn't use.

```text
E0105 decimals_like_python.flowt line 5
    print "{price:.1f}"
                  ^^^
.1f isn't a number Flowt can read.
Fix: to show 1 decimal, write "with 1 decimal" instead of ":.1f".
```

### E0106

An unknown escape in text.

```text
E0106 long_text_braces.flowt line 11
        \d+
        ^^
This \ is followed by something that has no meaning. Text can use \n for a new line, \t for a tab, \r for a carriage return, \" for a quote and \\ for a backslash.
Fix: write \\ to show a backslash.
```

### E0107

`{}` used wrongly in text.

```text
E0107 long_text_braces.flowt line 7
        p {
          ^
This { is never closed.
Fix: add } after the value, or write {{ to show a brace.
```

### E0108

`==` or `!=`.

```text
E0108 double_equals.flowt line 4
    if x == 11, print "hello"
         ^^
Flowt compares with a word: = only ever stores a value.
Fix: write "is" instead of "==".
```

### E0109

A reserved word used as a name.

```text
E0109 choice_forms.flowt line 32
        if
        ^^
"if" is a word Flowt keeps for itself, so a shape can't have that name.
Fix: pick another name.
```

### E0110

A name written in a form Flowt doesn't use.

```text
E0110 habits_math.flowt line 25
    print Math.PI
          ^^^^
Flowt has no Math.
Fix: write "pi", with "use math" at the top.
```

### E0111

Something is missing, or doesn't belong where it is.

```text
E0111 match_forms.flowt line 33
    match
    ^^^^^
A value is missing after match.
```

### E0112

Comparisons in a row.

```text
E0112 match_forms.flowt line 38
    print payment is Cash is true
                          ^^
Comparisons can't follow each other.
Fix: compare two values at a time and join them: "a < b and b < c".
```

### E0113

A block is missing.

```text
E0113 match_forms.flowt line 27
        Cash
        ^^^^
This "Cash" has no block: nothing is indented under it.
Fix: indent the lines that belong to it by 4 spaces.
```

### E0114

A line that does nothing.

```text
E0114 value_not_returned.flowt line 4
        x * 2
        ^^^^^
This line works out a value and then does nothing with it.
Fix: write "return" before it, store it in a name, print it, or remove the line.
```

### E0115

`break` or `continue` outside a loop.

```text
E0115 otherwise_forms.flowt line 44
    y = find of 1 otherwise break
                            ^^^^^
"break" only works inside a loop.
```

### E0116

A comma action used wrongly.

```text
E0116 otherwise_forms.flowt line 35
    if y is 0, y = find of 1 otherwise
                             ^^^^^^^^^
Only one simple action fits after the comma, and this "otherwise" starts a block.
Fix: remove the comma and indent the rest under this line.
```

### E0117

`else` without an `if`.

### E0118

Nested too deeply.

```text
E0118 any_inside_itself.flowt line 7
        more: List of Growing of List of Item
                      ^^^^^^^^^^^^^^^^^^^^^^^
Growing needs a Growing of something larger each time, which never ends.
Fix: use the same types for the Growing inside it.
```

### E0119

A line that can never run.

```text
E0119 never_runs.flowt line 5
        print n
        ^^^^^^^
This line can never run, because the "break" on line 4 always leaves first.
Fix: remove it, or move it above line 4.
```

### E0120

`return` outside a function.

```text
E0120 test_forms.flowt line 30
        return
        ^^^^^^
"return" only works inside a function.
```

### E0121

A call that doesn't follow its function's pattern.

```text
E0121 call_missing_part.flowt line 9
    greet
    ^^^^^
greet is written "greet _", so a value should follow here.
```

### E0122

A function's first line written wrongly.

```text
E0122 changing_headers.flowt line 8
    to b take
         ^^^^
A parameter's name should follow "take".
Fix: write it like "to archive take log".
```

### E0123

A function defined inside a block.

### E0124

A call inside a call without parentheses.

```text
E0124 nested_call.flowt line 4
    print double of double of 3
                    ^^^^^^
A call inside another call needs parentheses, so that it is clear what belongs together.
Fix: put ( ) around the inner call, from "double" to its last value.
```

### E0125

`with 2 decimals` used wrongly.

```text
E0125 decimals_outside_text.flowt line 3
    print x with 2 decimals
            ^^^^^^^^^^^^^^^
Choosing the decimals only works inside {} in text.
Fix: write "{x with 2 decimals}" with its quotes.
```

### E0126

A thing defined inside a block.

```text
E0126 choice_forms.flowt line 34
        choice Inner
        ^^^^^^
Choices can't be defined inside another block.
Fix: move it out to the start of a line, above or below this block.
```

### E0127

A thing's definition written wrongly.

```text
E0127 thing_forms.flowt line 20
        Float time
        ^^^^^
A field's name comes before its type.
Fix: write "time: Float".
```

### E0128

Making a thing without naming each field.

```text
E0128 call_slips.flowt line 25
    answer = Response("hi", 200)
                      ^^^^
Each value needs the name of its field when making Response.
Fix: write it like "Response()".
```

### E0129

Changing something that isn't a name, or part of one.

```text
E0129 remove_mistakes.flowt line 18
    remove at 0 from changing [1, 2]
                              ^^^^^^
This is a new value that nothing keeps, so changing it would do nothing.
Fix: store it in a name first, and change that.
```

### E0130

`otherwise` where it doesn't fit, or with the wrong thing after it.

```text
E0130 otherwise_forms.flowt line 47
    y = find of 1 else 3
                  ^^^^
"else" only goes with "if".
Fix: write "otherwise" for a value to use instead.
```

### E0131

`or nothing` or `or fails` written wrongly in a type.

```text
E0131 missing_written_type.flowt line 58
        w: (Int or nothing
           ^
This ( is never closed.
Fix: add ) after the type.
```

### E0132

A `use` line that is written wrongly, or isn't at the top.

```text
E0132 use_forms.flowt line 8
    use
    ^^^
The name of a part of the library should follow "use".
Fix: write one part of the library on each line, like "use files".
```

### E0133

The library has no part with this name.

### E0134

A `use` line that isn't needed.

```text
E0134 files_twice.flowt line 3
    use "parts/../parts/tools.flowt"
        ^^^^^^^^^^^^^^^^^^^^^^^^^^^^
Line 2 already says to use "parts/tools.flowt".
Fix: leave out this line.
```

### E0135

A `choice` that is written wrongly.

```text
E0135 choice_forms.flowt line 23
        cash
        ^^^^
Shapes start with a capital letter, and cash doesn't.
Fix: write Cash.
```

### E0136

A `match` that is written wrongly.

```text
E0136 match_forms.flowt line 32
        Cash, print 2
        ^^^^
The "else" above stands for all other shapes, so nothing can come after it.
Fix: move this above the "else".
```

### E0137

A `constant` that is written wrongly, or isn't at the top level.

```text
E0137 constant_forms.flowt line 15
        constant b = 1
        ^^^^^^^^
Constants can't be inside another block.
Fix: move it out to the start of a line.
```

### E0138

`any` or `needs` written wrongly.

```text
E0138 any_forms.flowt line 32
    thing Pair with any Item
               ^^^^
The first of these words is "of".
Fix: write it like "Pair of any Item".
```

### E0139

A file that another one uses, and that does things by itself.

```text
E0139 acts.flowt line 1
    total = 5
    ^^^^^^^^^
Another file uses this one, so it can't do anything by itself. Only the program can.
Fix: put this in a function, or use "constant" for a value that never changes.
```

### E0140

A file that uses itself.

### E0141

Leaving a parallel loop.

```text
E0141 parallel_leaves.flowt line 14
        if n is 2, break
                   ^^^^^
"break" would leave this "parallel" loop, and its other rounds may be running already.
Fix: use "continue" to end only this round, or leave out "parallel".
```

### E0142

Calling C outside of `unsafe`, or an `unsafe` that is written wrongly or not needed.

```text
E0142 foreign_unsafe_forms.flowt line 7
    unsafe print 3
    ^^^^^^
"unsafe" goes on a line of its own.
Fix: indent what belongs to it on the lines below.
```

### E0143

A `foreign` block that is written wrongly.

```text
E0143 foreign_names.flowt line 6
        to start as main
                 ^^^^^^^
main is a part of every Flowt program already.
```

### E0144

A `test` or a `check` that is written wrongly, or in the wrong place.

```text
E0144 test_forms.flowt line 24
        check
        ^^^^^
This doesn't say what to check.
Fix: write what has to be true after it, such as: check 1 + 1 is 2
```

### E0145

A function that calls itself with the same values, with math after that.

```text
E0145 calls_itself_again.flowt line 7
        return n * factorial of n - 1
                   ^^^^^^^^^^^^^^^^^^
This calls factorial with the same values again, and only then does the math after it.
Fix: write "factorial of (n - 1)", or "(factorial of n) - 1" if that is meant.
```

### E0146

Math after rounding, which is done with the rounded number.

```text
E0146 habits_math.flowt line 26
    print rounded_down of n / 2
          ^^^^^^^^^^^^^^^^^^^^^
This rounds first, and only then does the math after it.
Fix: write "rounded_down of (n / 2)", or "(rounded_down of n) / 2" if that is meant.
```

### E0199

Part of Flowt, but not built yet.

```text
E0199 planned_words.flowt line 3
    wait 5
    ^^^^
"wait" is planned for a later version of Flowt, but not built yet.
```

## Names, types and calls

### E0201

A name without a value.

```text
E0201 unknown_name.flowt line 3
    print totl
          ^^^^
There is no value called totl.
Fix: did you mean total?
```

### E0202

A name that may not have a value here.

```text
E0202 name_gone_after_loop.flowt line 4
    print last
          ^^^^
last only exists inside the loop on line 2.
Fix: store a starting value in last before line 2.
```

### E0203

A value of another type than the name holds.

```text
E0203 usual_wrong.flowt line 46
    print Late(size: "big")
                     ^^^^^
size holds an Int (a whole number), but this is Text.
```

### E0204

A number too large for its type.

### E0205

`+` on text.

```text
E0205 text_plus.flowt line 6
    print "total: " + 5
          ^^^^^^^^^^^^^
Text can't be joined with +.
Fix: put the values inside one text: "total: {5}".
```

### E0206

Math on something that isn't a number.

```text
E0206 any_bodies.flowt line 14
        return x + 1
               ^
+ works on numbers, but this is an Item.
```

### E0207

Comparing different kinds of value.

```text
E0207 any_bodies.flowt line 22
        return x is y
               ^^^^^^
This compares a First with a Second, which can never be equal.
```

### E0208

`&lt;` and its relatives on something that isn't a number.

```text
E0208 text_order_wrong.flowt line 7
    print 1 < "a"
              ^^^
< compares two numbers or two texts, but this is Text.
```

### E0209

A condition that isn't true or false.

```text
E0209 nothing_does_not_fit.flowt line 32
    if nothing, print 1
       ^^^^^^^
"if" needs something true or false, but this is nothing.
```

### E0210

`and`, `or` or `not` on something that isn't true or false.

```text
E0210 nothing_does_not_fit.flowt line 33
    print nothing and true
          ^^^^^^^
"and" works on true and false, but this is nothing.
```

### E0211

Storing into a loop variable.

```text
E0211 parameter_changed.flowt line 20
        n = 5
        ^
n is an item of the list that the loop on line 19 goes through, so it can only be looked at.
Fix: store the new value in another name.
```

### E0212

A loop variable whose name is in use.

```text
E0212 parameter_changed.flowt line 24
    for grid in [1, 2]
        ^^^^
grid is already in use since line 15.
Fix: pick another name for the loop to use.
```

### E0213

A range that isn't made of whole numbers.

### E0214

An unknown type.

```text
E0214 shape_almost.flowt line 8
    payment = Chash(amount: 1.0)
              ^^^^^
There is no type called Chash.
Fix: write Cash.
```

### E0215

A type written on a name that already has one.

### E0216

`//` or `%` on decimal numbers.

### E0217

A name that belongs to a function.

```text
E0217 function_values_names.flowt line 10
    double: function of Int returns Int = test
    ^^^^^^
double is a function, so a value can't have that name.
Fix: pick another name.
```

### E0218

An unknown function.

```text
E0218 misleading_words.flowt line 20
    print "{boxes 30}"
            ^^^^^
There is no function called boxes.
```

### E0219

A name from outside the function that uses it.

```text
E0219 function_changes_outside.flowt line 9
        total = total + n
                ^^^^^
total is stored outside this function, and a function only sees what it is given.
Fix: add a parameter for it, and pass total in when calling bump.
```

### E0220

Two functions with one name.

### E0221

Two parameters with one name.

### E0222

Storing into a parameter.

```text
E0222 parameter_stored.flowt line 3
        n = n + 1
        ^
n belongs to whoever called next, so next can look at it but not store into it.
Fix: store the new value in another name, or write "changing n" where next is defined and called.
```

### E0223

A value of the wrong type given to a function.

```text
E0223 map_use.flowt line 49
    add 5 to changing seen
        ^
seen holds Text, but this is an Int (a whole number).
```

### E0224

Using the result of a function that returns nothing.

```text
E0224 otherwise_wrong_type.flowt line 37
    x = check of 1 otherwise 3
        ^^^^^^^^^^
check doesn't return anything, so there is no value here.
Fix: call it on its own line, or make it return a value.
```

### E0225

A function that calls itself before its result type is known.

```text
E0225 recursion_unknown_result.flowt line 3
        half = power of base by (n // 2)
               ^^^^^^^^^^^^^^^^^^^^^^^^^
power calls itself here before its first "return", so what it returns isn't known yet.
Fix: write the type at the end of its first line, such as "returns Int".
```

### E0226

Returning a value of the wrong type.

```text
E0226 missing_not_in_header.flowt line 46
        if n is 0, return nothing
                          ^^^^^^^
clear never returns a value.
Fix: write "return" alone.
```

### E0227

A function that can end without returning its value.

```text
E0227 returns_missing.flowt line 2
    to size of n
       ^^^^
size returns Text on line 4, but it can also reach its end without returning anything.
Fix: add a "return" as its last line.
```

### E0228

A public function that doesn't state its types.

### E0229

A function that seems to change a name outside it.

```text
E0229 function_changes_outside.flowt line 7
        total = 5
        ^^^^^
This makes a new total that only exists inside reset, and nothing uses it. The total outside doesn't change.
Fix: return the value instead, and store it where reset is called.
```

### E0230

Sizes of numbers that don't mix.

```text
E0230 number_sizes_mixed.flowt line 15
    print small + big
          ^^^^^^^^^^^
This mixes an Int8 with an Int, and Flowt doesn't choose which one the answer should be.
Fix: convert one of them: "Int of small".
```

### E0231

Two things with one name.

```text
E0231 choice_names.flowt line 11
        Shape
        ^^^^^
Shape is the name of the choice itself.
Fix: give this shape another name.
```

### E0232

A field that is there twice.

```text
E0232 choice_forms.flowt line 31
            amount: Int
            ^^^^^^
There is already a field called amount on line 30.
Fix: give each field its own name.
```

### E0233

A field the thing doesn't have.

```text
E0233 field_unknown.flowt line 9
    reading.tiem = 3
            ^^^^
A Reading has no field called tiem.
Fix: did you mean time?
```

### E0234

A field left out when making a thing.

```text
E0234 usual_wrong.flowt line 44
    print Cash
          ^^^^
Cash has fields, so it is made with parentheses.
Fix: write "Cash()".
```

### E0235

`.field` on something that isn't a thing.

```text
E0235 any_bodies.flowt line 16
        print x.name
                ^^^^
Only a thing has fields, but x is an Item.
```

### E0236

`[0]` on something that isn't a list.

```text
E0236 map_use.flowt line 48
    print seen[0]
          ^^^^
Only lists and maps have items, but this is a Set of Text.
```

### E0237

A position that no list can have.

```text
E0237 list_position.flowt line 7
    print temps["a"]
                ^^^
A position in a list is a whole number, but this is Text.
```

### E0238

Different types in one list.

```text
E0238 choice_making.flowt line 30
    j = [Unpaid, 5]
                 ^
All items of a list have the same type. This list holds a Payment, but this is an Int (a whole number).
```

### E0239

An empty list that doesn't say what it will hold.

```text
E0239 map_types.flowt line 28
    k = []
        ^^
This list is empty, so Flowt can't tell what it will hold.
Fix: write its type where it is first stored: "k: List of Text = []".
```

### E0240

A thing that contains itself.

```text
E0240 thing_contains_itself.flowt line 8
        barn: Barn
              ^^^^
A Barn always needs another Barn inside through Farm, so making one would never end.
Fix: say that it may be missing: "barn: Barn or nothing".
```

### E0241

A `for` over something that isn't a list.

```text
E0241 nothing_does_not_fit.flowt line 34
    for n in nothing
             ^^^^^^^
"for" goes through a list, a map, a set, a text or a range, but this is nothing.
```

### E0242

A conversion that isn't from a number to a number.

```text
E0242 convert_other_kinds.flowt line 12
    print Float of temps
                   ^^^^^
Only numbers can be converted, but this is a List of Int.
```

### E0244

`-` on a type without negative numbers.

### E0245

A thing that holds too much directly.

### E0246

Using a value that may be missing without checking it.

```text
E0246 missing_known.flowt line 16
    print found * 2
          ^^^^^
found is nothing here. Line 15 makes sure of that.
```

### E0247

Checking for nothing where there is always a value.

```text
E0247 missing_never.flowt line 26
    print "a" is nothing
          ^^^^^^^^^^^^^^
This is Text, so it is never nothing.
Fix: leave out this check.
```

### E0248

`nothing` where there has to be a value, or where its type isn't known.

```text
E0248 constants_wrong.flowt line 23
    constant empty = nothing
                     ^^^^^^^
There has to be a value here, and this is nothing.
```

### E0249

A call that can fail, without saying what happens then.

```text
E0249 fail_not_handled.flowt line 28
    check of 3
    ^^^^^^^^^^
check can fail, so this line has to say what happens then.
Fix: write "otherwise" after the call, and then a value or an action such as "fail".
```

### E0250

`otherwise` after something that can't be missing or fail.

```text
E0250 otherwise_not_needed.flowt line 27
    z = find of 1 otherwise nothing
                            ^^^^^^^
This may already be nothing, so "otherwise nothing" changes nothing.
Fix: leave out "otherwise nothing".
```

### E0251

`fail` in a function whose first line doesn't say so.

```text
E0251 fail_not_in_header.flowt line 17
        if n > 3, fail "too large"
                  ^^^^^^^^^^^^^^^^
find can fail here, and its first line doesn't say so.
Fix: write "returns Int or fails" there, or "return nothing" here.
```

### E0252

A function that can return nothing without saying so in its first line.

```text
E0252 missing_not_in_header.flowt line 16
        return nothing
               ^^^^^^^
find can return nothing here, and its first line doesn't say so.
Fix: write "returns Int or nothing" at its end.
```

### E0253

A reason that isn't text.

```text
E0253 fail_reason.flowt line 9
        if n is 1, fail 5
                        ^
The reason after "fail" is a text, but this is an Int (a whole number).
Fix: write what went wrong in words, between quotes.
```

### E0254

A value after `otherwise` of another type than what it replaces.

```text
E0254 otherwise_wrong_type.flowt line 32
    print word of 1 otherwise 3
                              ^
This takes the place of Text, but it is an Int (a whole number).
```

### E0255

A block after `otherwise` that has no value and doesn't leave.

```text
E0255 otherwise_must_leave.flowt line 20
    x = find of 1 otherwise
                  ^^^^^^^^^
The lines under this "otherwise" can reach their end, and then there is no value for this line.
Fix: end them with "fail", or write a value after "otherwise".
```

### E0256

`problem`, or `fail` without a reason, where nothing failed.

```text
E0256 problem_misused.flowt line 11
    print problem
          ^^^^^^^
There is no problem here. It only exists after the "otherwise" of a call that failed.
```

### E0257

`is in` with something that can't be there, or that nothing can be in.

```text
E0257 is_in_types.flowt line 14
    print 5 is in "5"
          ^
"5" holds Text, so an Int (a whole number) can never be in it.
```

### E0258

Asking for the shape of something that isn't a choice.

```text
E0258 choice_wrong_checks.flowt line 16
    print 5 is Cash
          ^
Only a choice has shapes, but this is an Int (a whole number).
```

### E0259

A choice that has no such shape.

```text
E0259 match_shapes.flowt line 36
        Circle, print 1
        ^^^^^^
A Payment has no shape called Circle.
Fix: use one it has: Cash, Card and Unpaid.
```

### E0260

Part of a `match` that can never run.

```text
E0260 match_shapes.flowt line 30
        Cash, print 3
        ^^^^
Line 27 already deals with Cash, so this never runs.
Fix: remove it.
```

### E0261

A `match` that leaves shapes out.

```text
E0261 match_shapes.flowt line 23
    match payment
    ^^^^^^^^^^^^^
This "match" has nothing for Card, which payment can also be.
Fix: add a line "Card" with what to do then.
```

### E0262

A field of a value that may have another shape.

```text
E0262 choice_unchecked.flowt line 30
    print payment.digits
                  ^^^^^^
payment can be Cash, Card or Unpaid here, so its fields can't be used before a check.
Fix: put this under "if payment is Card".
```

### E0263

Storing into a constant, or giving another value its name.

```text
E0263 constants_wrong.flowt line 29
    tax = 0.5
    ^^^
tax is a constant, so it can't change.
Fix: store the new value in another name.
```

### E0264

A constant whose value needs the running program.

```text
E0264 constants_wrong.flowt line 21
    constant own = own
                   ^^^
own can't be used to work out its own value.
Fix: write its value here.
```

### E0265

Nothing says which type a thing for any type is for.

```text
E0265 map_types.flowt line 20
    d: Set = [1]
       ^^^
Set has to say what is in it.
Fix: write it like "Set of Text".
```

### E0266

A type that lacks what a function needs, such as an order.

```text
E0266 lists_library_wrong.flowt line 13
    sort changing flags
    ^^^^^^^^^^^^^^^^^^^
sort has to compare values with <, and a Bool has no order.
Fix: use it with numbers or text.
```

### E0267

A key or a value that a map or a set can't have.

```text
E0267 map_use.flowt line 24
    prices[1] = 2.0
           ^
Each key of prices is Text, but this is an Int (a whole number).
```

### E0268

A function that can't be the value that is needed here.

```text
E0268 function_values_unknown.flowt line 21
    print mapped of [1] by area
                           ^^^^
area is called with 2 values, and the function that is needed here with 1.
```

### E0269

Something public that needs something that isn't.

```text
E0269 public_with_private.flowt line 8
        secret: Secret
                ^^^^^^
Open is public and Secret isn't, so another file that uses Open couldn't see what Secret is.
Fix: write "public thing Secret" on line 5.
```

### E0270

A parallel loop through something that isn't a list or a range.

```text
E0270 parallel_through.flowt line 4
    parallel for letter in "abc"
                           ^^^^^
A "parallel" loop goes through a list or a range, but this is Text.
Fix: go through a list of its letters: "letters of" in "use text" gives one.
```

### E0271

A type that C doesn't know.

```text
E0271 foreign_types.flowt line 24
        to i returns Bird
                     ^^^^
A function in C can't return a Bird.
Fix: use a number, a Bool, a Text or a Handle. The last two can also be "or nothing".
```

### E0272

A function in C that is described in two ways.

```text
E0272 foreign_twice.flowt line 4
        to other_absolute of n: Int returns Int as abs
           ^^^^^^^^^^^^^^
This is the same function in C as on line 3, and the types there are different.
Fix: describe it once.
```

### E0273

A check that something fails, when it never can.

```text
E0273 test_meaning.flowt line 18
        check double of 2 fails
              ^^^^^^^^^^^
This can't fail, so there is nothing to check here.
Fix: leave out "fails", or call a function whose first line says "or fails".
```

### E0274

A field whose usual value isn't known before the program runs.

```text
E0274 usual_wrong.flowt line 21
        called: Int = double of 2
                      ^^^^^^^^^^^
A usual value is known before the program runs, so it can't come from a function.
Fix: write the value here, or give the field its value where the thing is made.
```

### E0275

A usual value that needs itself.

```text
E0275 usual_wrong.flowt line 26
        parts: List of Wrong = [Wrong()]
        ^^^^^
Making this needs the usual value of parts again, so it would never end.
Fix: give parts another usual value, such as an empty list, or none.
```

### E0276

How a thing is copied and freed.

```text
E0276 care_lines.flowt line 8
        copied by copy_twice
        ^^^^^^
This thing says "copied by" already.
Fix: leave one of them out.
```

### E0277

A slip in a pattern, so that it wouldn't fit what it should.

```text
E0277 pattern_slips.flowt line 14
    print fields_like "<a>-<b>-<a>" in line otherwise fail "It looks different."
                      ^^^^^^^^^^^^^
"a" is in this pattern twice, and only the last one would count.
Fix: give one of them another name, or none: "<>" or "<: digits>".
```

### E0278

Showing a shared value in place of what is in it.

```text
E0278 shared_shown.flowt line 17
    print visits
          ^^^^^^
visits is shared, and this would show how and not what is in it.
Fix: write "now_in visits".
```

## Who owns a value

### E0301

Using a value after giving it away.

```text
E0301 any_owners.flowt line 16
        print x
              ^
You gave x away on line 15, so you can't use it here.
Fix: use "y = copy of x" on line 15.
```

### E0302

Storing an existing value without choosing to copy or give it.

```text
E0302 list_store_plain.flowt line 32
    names = names
            ^^^^^
This stores names in itself, which does nothing.
Fix: remove this line.
```

### E0303

Returning or giving away a value that belongs to the caller.

```text
E0303 constants_given.flowt line 9
    keep give days
         ^^^^^^^^^
days is a constant, so it can't be given away.
Fix: write "copy of days".
```

### E0304

Returning or giving away part of a list, or of a new value.

```text
E0304 give_part.flowt line 24
        keep give one
             ^^^^^^^^
one is part of a list, and part of a list can't be given away.
Fix: write "copy of one".
```

### E0305

Changing a list while a `for` goes through it.

```text
E0305 give_looped_list.flowt line 14
        keep give list
             ^^^^^^^^^
The loop on line 13 is still going through list, so list can't be given away here.
Fix: write "copy of list".
```

### E0306

Changing a value, or giving it away, while the same line uses it.

```text
E0306 changing_twice.flowt line 27
    hand of names to give names
                     ^^^^^^^^^^
This line is still using names, so it can't give names away.
Fix: write "copy of names".
```

### E0307

`give` where nothing takes the value, or where it is new already.

```text
E0307 give_nowhere.flowt line 19
        return give names
               ^^^^^^^^^^
"return" already hands the value over.
Fix: write "return names".
```

### E0308

`give` on something that is copied freely.

```text
E0308 give_number.flowt line 9
    m = give n
        ^^^^^^
n is an Int (a whole number), which is copied without asking, so there is nothing to give away.
Fix: leave out "give".
```

### E0309

Giving a value away where the code may run again, or not at all.

```text
E0309 give_in_loop.flowt line 9
        keep give names
             ^^^^^^^^^^
names is from before this loop, so the next time round there is nothing left to give away.
Fix: write "copy of names", or store a new value in names after this.
```

### E0310

A call that changes something in the middle of a line.

```text
E0310 changing_in_expression.flowt line 18
    numbers = [next from changing seed]
               ^^^^^^^^^^^^^^^^^^^^^^^
This call changes something, so it can't be in the middle of a line, where that is easy to miss.
Fix: store what it returns first, on a line like "result = next from changing seed".
```

### E0311

Giving away what a function only borrowed to change, without a new value in its place when the function ends.

```text
E0311 changing_not_filled.flowt line 15
        keep give list
             ^^^^^^^^^
list belongs to whoever called empty, so it needs a new value before empty ends.
Fix: store a new value in list after this, or write "copy of list".
```

### E0312

Changing something that other rounds of a parallel loop can see.

```text
E0312 parallel_changes.flowt line 23
        numbers[0] = n
        ^^^^^^^^^^^^^^
This changes numbers, which every round of the "parallel" loop can see. They run at the same time, so none of them can change it.
Fix: add what each round finds to a list outside, and work with that list after the loop. Or leave out "parallel".
```

### E0313

Looking at a list that other rounds of a parallel loop add to.

```text
E0313 parallel_looks_at_added.flowt line 5
        print count of done
                       ^^^^
The other rounds add to done at the same time, so a round can't look at what is in it.
Fix: look at done after the loop, or leave out "parallel".
```

## While a program runs

### E0901

A whole number grew too large or too small.

```text
E0901 overflow_add.flowt line 5
    n = n + 1
        ^^^^^
The answer doesn't fit in an Int, so the program stopped. An Int goes from -9223372036854775808 to 9223372036854775807.
```

### E0902

Whole-number division by zero.

```text
E0902 divide_by_zero.flowt line 5
        print "10 // {n} is {10 // n}"
                             ^^^^^^^
This divides by zero, which has no answer, so the program stopped.
Fix: check that the number after // is not 0 first.
```

### E0903

Out of memory.

### E0904

The output couldn't be written.

### E0905

Functions kept calling each other until there was no room left.

```text
E0905 recursion_forever.flowt line 5
    to count_all of n
       ^^^^^^^^^
count_all kept calling itself until there was no room left, so the program stopped.
Fix: make sure there is always a point where it stops calling itself, or use a loop.
```

### E0906

A position that isn't in the list.

```text
E0906 item_after_last.flowt line 5
    print temps[i + 1]
          ^^^^^^^^^^^^
This asks for item 2 of a list that holds 2, so the program stopped. The first item is number 0.
```

### E0907

A conversion whose result doesn't fit.

```text
E0907 conversion_negative.flowt line 3
    print UInt64 of n
          ^^^^^^^^^^^
This number doesn't fit in a UInt64, so the program stopped. A UInt64 goes from 0 to 18446744073709551615.
```

### E0908

The average, smallest or largest of nothing.

```text
E0908 average_of_empty.flowt line 4
    print average of temps
          ^^^^^^^^^^^^^^^^
This list is empty, so it has no average, and the program stopped.
Fix: check that the "count of" the list is not 0 first.
```

### E0909

Lists or things inside each other, too deep to follow.

### E0910

The program itself says `fail`.

```text
E0910 fail_passed_on.flowt line 11
    print half of 9 by 0 otherwise fail
                                   ^^^^
The program stopped: There is nobody to split 9 with.
```

### E0911

Something in a test that isn't true.

```text
E0911 wrong.flowt line 49
        check oldest of [] is 3
              ^^^^^^^^^^^^
This is nothing, and not 3.
```
