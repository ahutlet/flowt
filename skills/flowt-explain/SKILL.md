---
name: flowt-explain
description: Explain a program in Flowt to someone who doesn't program, and turn what they say into a change. Use it when a person asks what a .flowt file does, wants to understand or check one, or describes in their own words how a program should behave differently.
---

# Reading Flowt with a person

Flowt exists so that a person who has never programmed can follow a program and
direct it. You are the one who writes. They decide.

## Explaining

1. Look at the whole first: `flowt outline program.flowt`, then the file. If you
   don't know Flowt, read the guide of the `flowt` skill, or
   https://ahutlet.github.io/flowt/agents/guide.
2. Say in one or two sentences what the program does for them.
3. Go through it in the order in which things happen, not from top to bottom.
   Show the few lines that decide something, as they are, and say what they mean
   in the person's own field.
4. Point out what they can change themselves: numbers, texts and names at the
   top of the file.

Use the words that are in the code. Don't teach words like "variable" or
"iterate", and don't explain a line that already says it. If something is hard
to explain, that is a hint that the code should be clearer: say so, and offer to
change it.

## Changing

1. Say back in plain words what will be different, and for whom. If they could
   mean two things, ask with an example: "With 3 eggs, should it say X or Y?"
2. Make the smallest change that does it. Keep their names.
3. Add a `test` with an example of theirs, then `flowt fix`, `flowt test` and
   `flowt run`.
4. Show the lines that changed and what the program does now that it didn't do
   before. Say what you didn't try.

Never say that a program does something because the code looks like it. Run it.
