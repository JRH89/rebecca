//! What `rebecca learn` teaches. Every answer and every check is run by the tests.

pub struct Lesson {
    pub title: &'static str,
    pub teach: &'static str,
    /// Code to look at. In the first part it's run too, so what it shows is what it does.
    pub example: &'static str,
    pub task: &'static str,
    /// Run before the learner starts, for lessons that need something to work with.
    pub start: &'static str,
    /// Things that must be true, in order, and what to say about the first one that isn't.
    /// `$output` is what the last code printed, and `$code` is what was written.
    pub checks: &'static [(&'static str, &'static str)],
    pub hint: &'static str,
    pub answer: &'static str,
    /// In the second part: the code in the app that the answer takes the place of. Empty to add the
    /// answer at the end.
    pub replaces: &'static str,
}

const LESSON: Lesson = Lesson {
    title: "",
    teach: "",
    example: "",
    task: "",
    start: "",
    checks: &[],
    hint: "",
    answer: "",
    replaces: "",
};

/// Said instead of asking about an app: every `test` block in it has to pass.
pub const TESTS_PASS: &str = "tests pass";

/// The first part: one idea at a time, typed at a prompt.
pub const WORDS: &[Lesson] = &[
    Lesson {
        title: "Say something",
        teach: "A program is a list of things to do. `print` shows something on the screen.\nWords go in quotes, so Rebecca knows they're yours and not hers.",
        example: "print \"Hello!\"",
        task: "Print your name.",
        checks: &[(
            "$output.trim != \"\"",
            "Nothing was printed. Write `print`, then your name in quotes.",
        )],
        hint: "It's just like the example, with your name instead of Hello!",
        answer: "print \"Ada\"",
        ..LESSON
    },
    Lesson {
        title: "Give things a name",
        teach: "A name that starts with `$` remembers something for you. To use it inside a\nsentence, put it in `{ }`.",
        example: "$pet = \"Milo\"\nprint \"This is {$pet}.\"",
        task: "Put a city you like in `$city`. Then print a sentence with `$city` in it.",
        checks: &[
            ("$city.len > 0", "There's no `$city` yet. Start with `$city =`."),
            (
                "$city in $output",
                "`$city` is there. Now print a sentence with `{$city}` in it.",
            ),
        ],
        hint: "Two lines. The first starts with `$city =` and the second with `print`.",
        answer: "$city = \"Lisbon\"\nprint \"I love {$city}.\"",
        ..LESSON
    },
    Lesson {
        title: "Numbers",
        teach: "Numbers don't need quotes. `+` and `-` do what you think, `*` is times and `/` is\ndivided by.",
        example: "$apples = 4\nprint $apples * 2 + 1",
        task: "A pizza costs 12 and you buy 3. Let Rebecca work out the price, in `$total`.",
        checks: &[
            ("$total != null", "There's no `$total` yet. Start with `$total =`."),
            ("$total == 36", "That's not the price of 3 pizzas. Try `$total = 12 * 3`."),
        ],
        hint: "Multiply with `*`.",
        answer: "$total = 12 * 3",
        ..LESSON
    },
    Lesson {
        title: "Play with words",
        teach: "Put a dot after something to ask it for more. Text can tell you its length, turn\naround, or shout.",
        example: "$pet = \"Milo\"\nprint $pet.len\nprint $pet.reverse\nprint $pet.upper",
        task: "There's a secret in `$secret`, but it's back to front. Print it the right way around.",
        start: "$secret = \"noom eht ot su teem\"",
        checks: &[(
            "\"meet us to the moon\" in $output.lower",
            "That's not it. Print `$secret`, turned around.",
        )],
        hint: "One of the three lines in the example turns text around.",
        answer: "print $secret.reverse",
        ..LESSON
    },
    Lesson {
        title: "Mistakes are fine",
        teach: "Everybody makes mistakes, all day long. Rebecca shows you where it went wrong, and\nusually how to fix it.",
        example: "",
        task: "I made a list called `$colors`. This line has a mistake in it. Type it anyway, see\nwhat Rebecca says, and then fix it:\n\n    print $colros.len",
        start: "$colors = [\"red\", \"green\", \"blue\"]",
        checks: &[(
            "$output.trim == \"3\"",
            "It should print how many colors there are, which is 3.",
        )],
        hint: "Look at the hint in the error. It knows which name you meant.",
        answer: "print $colors.len",
        ..LESSON
    },
    Lesson {
        title: "Make a choice",
        teach: "`if` does something only when it's true, and `else` is for when it isn't. `==` asks\nif two things are the same. `<` is less, `>` is more, and `>=` is that much or more.",
        example: "$weather = \"rain\"\nif $weather == \"rain\" {\n  print \"Take a coat\"\n} else {\n  print \"Have fun\"\n}",
        task: "Someone's age is in `$age`. Print `welcome` if it's 18 or more, and `too young` if not.",
        start: "$age = 20",
        checks: &[
            (
                "\"welcome\" in $output.lower",
                "This person is 20, so it should print welcome.",
            ),
            (
                "not (\"young\" in $output.lower)",
                "It printed both. The second one goes in the `else { }`.",
            ),
            (
                "\"else\" in $code or \"unless\" in $code",
                "Right for this person. Now do it with `else`, for people who are too young.",
            ),
        ],
        hint: "Start with `if $age >= 18 {`. A line with an open `{` waits for the rest.",
        answer: "if $age >= 18 {\n  print \"welcome\"\n} else {\n  print \"too young\"\n}",
        ..LESSON
    },
    Lesson {
        title: "Lists",
        teach: "Square brackets hold many things in one place. The first one is number 0.\n(Everyone finds that odd. `.first` works too.)",
        example: "$pets = [\"cat\", \"dog\"]\n$pets.push \"fish\"\nprint $pets.len\nprint $pets.first\nprint $pets.join(\" and \")",
        task: "Make a list called `$foods` with three things you like to eat.",
        checks: &[
            ("$foods != null", "There's no `$foods` yet. Start with `$foods = [`."),
            (
                "$foods.type == \"list\"",
                "`$foods` isn't a list yet. Put everything between `[` and `]`.",
            ),
            ("$foods.len >= 3", "That's a list! It needs three things in it."),
        ],
        hint: "Put quotes around each food, and commas between them.",
        answer: "$foods = [\"soup\", \"bread\", \"plums\"]",
        ..LESSON
    },
    Lesson {
        title: "Again and again",
        teach: "`for` does the same thing for everything in a list. `1..3` is every number from 1\nto 3.",
        example: "for $pet in [\"cat\", \"dog\"] {\n  print \"Feed the {$pet}\"\n}\nfor $n in 1..3 { print $n }",
        task: "Print the numbers from 1 to 10. Don't type them all!",
        checks: &[(
            "$output.trim.lines.map(.trim) == [\"1\", \"2\", \"3\", \"4\", \"5\", \"6\", \"7\", \"8\", \"9\", \"10\"]",
            "It should print 1 to 10, each on its own line.",
        )],
        hint: "The last line of the example goes to 3. Yours goes to 10.",
        answer: "for $n in 1..10 { print $n }",
        ..LESSON
    },
    Lesson {
        title: "Teach Rebecca a new word",
        teach: "`fn` makes a new word. What it needs goes in brackets, and what comes after `=>` is\nits answer.",
        example: "fn double($n) => $n * 2\nprint double(21)",
        task: "Make a word called `greet` that takes a `$name` and answers with a greeting:\n`greet(\"Ada\")` should be `Hi, Ada!`",
        checks: &[
            (
                "greet(\"Ada\") != 0",
                "I can't use `greet` yet. Start with `fn greet($name) =>`.",
            ),
            (
                "greet(\"Ada\") == \"Hi, Ada!\"",
                "`greet(\"Ada\")` works, but it should be exactly `Hi, Ada!`",
            ),
            (
                "greet(\"Bo\") == \"Hi, Bo!\"",
                "That works for Ada, but Bo gets the same. Use `{$name}` in the text.",
            ),
        ],
        hint: "After the `=>` comes text in quotes, with `{$name}` in it.",
        answer: "fn greet($name) => \"Hi, {$name}!\"",
        ..LESSON
    },
    Lesson {
        title: "Pick and change",
        teach: "`filter` keeps what you want from a list, and `map` changes everything in it. Say\nwhat you call each thing, then `=>`, then what to do with it.",
        example: "$ages = [31, 8, 45, 12]\nprint $ages.filter($age => $age < 18)\nprint $ages.map($age => $age + 1)",
        task: "Put the prices that are more than 10 in `$expensive`. They're all in `$prices`.",
        start: "$prices = [4, 12, 7, 20]",
        checks: &[
            ("$expensive != null", "There's no `$expensive` yet. Start with `$expensive =`."),
            (
                "$expensive == [12, 20]",
                "Not quite. `$expensive` should only have 12 and 20 in it.",
            ),
        ],
        hint: "`$expensive = $prices.filter(...)`, and in the brackets something like the example.",
        answer: "$expensive = $prices.filter($price => $price > 10)",
        ..LESSON
    },
    Lesson {
        title: "Things with parts",
        teach: "Curly brackets hold things that belong together, each with its own name. A dot gets\none back out.",
        example: "$pet = { name: \"Milo\", age: 3 }\nprint \"{$pet.name} is {$pet.age}.\"\n$pet.age += 1\nprint $pet.age",
        task: "Make a `$book` with a `title` and a number of `pages`.",
        checks: &[
            ("$book != null", "There's no `$book` yet. Start with `$book = {`."),
            ("$book.title.len > 0", "Your book needs a `title`, with quotes around it."),
            (
                "$book.pages > 0",
                "Your book has a title. Give it `pages` too, a number without quotes.",
            ),
        ],
        hint: "Write `name: value` for each part, with a comma between them.",
        answer: "$book = { title: \"Momo\", pages: 288 }",
        ..LESSON
    },
    Lesson {
        title: "All together now",
        teach: "You know enough to make things now. One more trick: `repeat` says the same text\nmany times.",
        example: "print \"ha\".repeat(3)",
        task: "Print these stairs. Three lines do it, or even one.\n\n    #\n    ##\n    ###\n    ####",
        checks: &[
            (
                "\"#\" in $output",
                "There are no stairs yet. Print a `#` to start with.",
            ),
            (
                "$output.trim.lines.map(.trim) == [\"#\", \"##\", \"###\", \"####\"]",
                "Those aren't quite the same stairs. The first has one #, and the last has four.",
            ),
        ],
        hint: "Go through `1..4` with `for`, and use each number to repeat a `#`.",
        answer: "for $n in 1..4 { print \"#\".repeat($n) }",
        ..LESSON
    },
];

/// The file that the second part starts with.
pub const FIRST_APP: &str = "#define CHILL

get \"/\" {
  page \"My page\" {
    heading \"Change me\"
  }
}
";

/// The second part: a real website, in a real file.
pub const WEBSITE: &[Lesson] = &[
    Lesson {
        title: "Your own page",
        teach: "`get \"/\"` says what to show when someone visits your site, and `page` holds what they\nsee.",
        example: "",
        task: "Change the heading to anything you like, and save the file.",
        checks: &[
            ("visit(\"/\").status == 200", "I can't find a page at `/`."),
            ("not (\"Change me\" in visit(\"/\"))", "It still says \"Change me\"."),
        ],
        hint: "Find the line `heading \"Change me\"` and change the words between the quotes.",
        replaces: "    heading \"Change me\"\n",
        answer: "    heading \"Ada's page\"\n",
        ..LESSON
    },
    Lesson {
        title: "More on the page",
        teach: "Pages are made of blocks. A `card` is a box, and what goes in it goes between `{` and\n`}`. There's also `text`, `button`, `image`, `list`, `row` and many more.",
        example: "card {\n  subheading \"Milo\"\n  text \"A very good cat.\"\n}",
        task: "Under your heading, add a card with something about you.",
        checks: &[(
            "\"class=\\\"card\" in visit(\"/\").html",
            "There's no card on your page yet.",
        )],
        hint: "Put it on the line after your heading, before the `}`.",
        replaces: "    heading \"Ada's page\"\n",
        answer: "    heading \"Ada's page\"\n    card {\n      subheading \"About me\"\n      text \"I'm learning Rebecca.\"\n    }\n",
        ..LESSON
    },
    Lesson {
        title: "Change how it looks",
        teach: "One line changes the look of a whole site, in light and dark. The themes are\npaper, midnight, candy, terminal, forest, sunset, seaside, mono and neon.",
        example: "theme forest",
        task: "Pick a theme and put it at the end of your file, outside every `{ }`.",
        checks: &[(
            "$code.lines.any(.trim.starts_with(\"theme \"))",
            "I don't see a theme yet. It's a line like `theme forest`.",
        )],
        hint: "It goes on its own line, after the last `}`.",
        answer: "\ntheme sunset\n",
        ..LESSON
    },
    Lesson {
        title: "Your own style",
        teach: "`style` changes one kind of block everywhere. `hover` is for when someone points at\nit. `rebecca styles` shows everything you can write.",
        example: "style card {\n  border: 2 dashed purple\n  hover { rotate: 1 }\n}",
        task: "Give your cards a style of their own.",
        checks: &[(
            "$code.lines.any(.trim.starts_with(\"style \"))",
            "I don't see a style yet. It starts with `style card {`.",
        )],
        hint: "Copy the example to the end of your file, then play with it.",
        answer: "\nstyle card {\n  padding: 28\n  hover { lift: 6 }\n}\n",
        ..LESSON
    },
    Lesson {
        title: "Remember things",
        teach: "A `model` is something your site remembers, even after a restart. `resource` makes\nevery page for it: a list, a form to add one, and pages to change and delete them.",
        example: "model Pet {\n  name: text required\n  age: number\n}\n\nresource Pet",
        task: "Make a guest book: a model called `Message` with a `name` and some `words`, both\ntext, and a `resource` for it. Then go to /messages in your browser and add one.",
        checks: &[
            (
                "Message.count >= 0",
                "There's no `Message` yet. Start with `model Message {`.",
            ),
            (
                "Message.create({ name: \"Bo\", words: \"Hi\" }).words == \"Hi\"",
                "A `Message` needs a `name: text` and a `words: text`.",
            ),
            (
                "visit(\"/messages\").status == 200",
                "The model is there. Add `resource Message` to get pages for it.",
            ),
        ],
        hint: "It's the example, with `Message` instead of `Pet`, and `words: text` for the age.",
        answer: "\nmodel Message {\n  name: text required\n  words: text required\n}\n\nresource Message\n",
        ..LESSON
    },
    Lesson {
        title: "Show what you remember",
        teach: "`Message.all` is a list of everything you saved, so `for` works on it. Inside a page,\nyou can mix code and blocks however you like.",
        example: "for $pet in Pet.all {\n  card {\n    strong $pet.name\n    text \"{$pet.age} years old\"\n  }\n}",
        task: "On your home page, show the name and the words of every message.",
        checks: &[
            (
                "Message.create({ name: \"Guido\", words: \"What a lovely place\" })\n\"What a lovely place\" in visit(\"/\")",
                "I left a message, but its `words` aren't on your home page.",
            ),
            (
                "\"Guido\" in visit(\"/\")",
                "I can see the words. Show the `name` too.",
            ),
        ],
        hint: "Put a `for $message in Message.all { ... }` in your page, under your card.",
        replaces: "      text \"I'm learning Rebecca.\"\n    }\n",
        answer: "      text \"I'm learning Rebecca.\"\n    }\n    for $message in Message.all {\n      card {\n        strong $message.name\n        text $message.words\n      }\n    }\n",
        ..LESSON
    },
    Lesson {
        title: "Ask for something",
        teach: "`form` makes a form with a box for everything in a model. It checks what people type,\nand `to:` says where to send it. The pages at /messages already know what to do.",
        example: "form Pet, to: \"/pets\"",
        task: "Put a form on your home page, so people can leave a message right there.",
        checks: &[
            (
                "\"<form\" in visit(\"/\").html",
                "There's no form on your home page yet.",
            ),
            (
                "\"name=\\\"words\\\"\" in visit(\"/\").html and \"action=\\\"/messages\\\"\" in visit(\"/\").html",
                "There's a form! It should be `form Message, to: \"/messages\"`.",
            ),
        ],
        hint: "One line, inside your page.",
        replaces: "    for $message in Message.all {\n",
        answer: "    form Message, to: \"/messages\"\n    for $message in Message.all {\n",
        ..LESSON
    },
    Lesson {
        title: "Keep it fresh",
        teach: "What's in a `live` block keeps itself up to date. When someone changes something,\neverybody who's looking sees it right away, without loading the page again.",
        example: "live {\n  text \"{Pet.count} pets so far\"\n}",
        task: "Put your messages in a `live` block. Then open your site in two windows, and leave a\nmessage in one of them.",
        checks: &[
            (
                "\"data-live>\" in visit(\"/\").html",
                "Nothing on your home page is live yet. Put `live {` before your `for`, and `}` after it.",
            ),
            (
                "Message.create({ name: \"Guido\", words: \"What a lively place\" })\n\"What a lively place\" in visit(\"/\").html.split(\"data-live>\").last",
                "There's a `live` block, but the messages aren't in it.",
            ),
        ],
        hint: "The whole `for` goes inside: `live { for $message in Message.all { ... } }`.",
        replaces: "    for $message in Message.all {\n      card {\n        strong $message.name\n        text $message.words\n      }\n    }\n",
        answer: "    live {\n      for $message in Message.all {\n        card {\n          strong $message.name\n          text $message.words\n        }\n      }\n    }\n",
        ..LESSON
    },
    Lesson {
        title: "Let people in",
        teach: "Accounts are a lot of work to make. Here it's one word, `auth`: you get pages to sign\nup, log in and log out, and passwords are stored safely. `$user` is whoever is logged in.",
        example: "auth",
        task: "Let people sign up on your site. Then make an account in your browser.",
        checks: &[(
            "visit(\"/signup\").status == 200",
            "Nobody can sign up yet. Write `auth` on a line of its own.",
        )],
        hint: "It goes outside every `{ }`, like the theme.",
        answer: "\nauth\n",
        ..LESSON
    },
    Lesson {
        title: "Know that it works",
        teach: "A `test` visits your site like a person would, and `expect` says what should be true.\nTests use an empty copy, so they never touch what you saved.",
        example: "test \"people can leave a message\" {\n  Message.create name: \"Bo\", words: \"Hi\"\n  expect \"Bo\" in visit(\"/\")\n}",
        task: "Add a test for your home page.",
        checks: &[
            (
                "$code.lines.any(.trim.starts_with(\"test \"))",
                "I don't see a test yet. It starts with `test \"...\" {`.",
            ),
            (
                TESTS_PASS,
                "There's a test, and it says something isn't right. `rebecca test first-app` says what.",
            ),
        ],
        hint: "You can copy the example to the end of your file.",
        answer: "\ntest \"the home page works\" {\n  expect visit(\"/\").status == 200\n}\n",
        ..LESSON
    },
];
