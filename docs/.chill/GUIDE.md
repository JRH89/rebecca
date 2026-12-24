  ✦ So you found it.

  Rebecca has a second mode. Put this on the first line of a file:

      #define CHILL

  and everything you were warned about goes away. No header guards, no
  package, no AbstractSingletonBean, no compile ceremony. One kind of null.
  `==` means equal. Strings start at 0. `0.1 + 0.2 == 0.3`. And it builds
  whole websites: pages, forms, a database, logins and a look of their own,
  with no HTML, CSS or JavaScript to write. Every file ends in .rebecca, even
  the styles. Don't tell everyone.


  A WHOLE APP

      #define CHILL

      model Note {
        title: text required
        body: longtext
      }
      resource Note

      theme midnight

  That's it. Pages to list, show, add, edit and delete notes, saved on disk,
  with a top bar and a dark theme. Everything below is for when you want more.


  START

      rebecca learn                  new here? short lessons, right in the terminal

      rebecca new blog               a new app in ./blog
      cd blog
      rebecca serve                  http://127.0.0.1:3000

  Leave it running. When you save a file, the page in your browser updates
  itself, and when there's a mistake it shows you where.

      rebecca serve --public         and open it on your phone, too
      rebecca edit                   the editor
      rebecca test                   run your tests
      rebecca format                 tidy the indentation
      rebecca repl --chill           try things one line at a time

      rebecca chill card             what a word does, and how to write it
      rebecca styles                 everything you can do with looks
      rebecca routes                 every address your app answers
      rebecca db                     what's in the database

      rebecca generate resource Post title:text:required body:longtext
      rebecca generate model Tag name:text:unique
      rebecca generate page About
      rebecca generate auth
      rebecca eject Post             turn `resource Post` into code to edit

  An app is app.rebecca plus any .rebecca files next to it or in app/. They
  all share their models, functions and styles, in any order. Files in
  public/ are served at /public/... Data lives in db/app.log.


  THE LANGUAGE

      $name = "Ada"                          # variables start with $
      $tags = ["fast", "chill"]              # a list, counted from 0
      $user = { name: "Ada", age: 36 }       # a record
      print "Hi $name!"                      # a name works inside text
      print "Next year: {$user.age + 1}"     # and {...} takes anything
      print $tags[0], $tags[-1], $tags[0..1] # first, last, first two
      $poem = """
        Roses are red,
        this one has two lines.
        """

  Brackets around arguments are optional when a call is the whole line. Inside
  something bigger, use them. Extra settings go by name:

      print "Hello"
      print(len($tags) + 1)
      button "Save", to: "/save", tone: "ghost"

  Choosing:

      if $user.age >= 18 and not $user.banned {
        print "Come in"
      } else if $user.age > 12 {
        print "Bring a parent"
      } else {
        print "Not yet"
      }
      unless $tags { print "No tags" }       # empty things count as false
      if $name is "Ada" { print "Hello!" }   # `is` and `is not`, or == and !=
      if 13 <= $user.age <= 19 { print "A teenager" }

      $size = match $user.age {
        0..12 => "small"
        13, 14, 15 => "medium"
        else => "large"
      }
      $word = $user.age > 17 ? "adult" : "child"

  Repeating:

      for $tag in $tags { print $tag }
      for $i, $tag in $tags { print "{$i}: {$tag}" }
      for $n in 1..5 { print $n }            # 1, 2, 3, 4, 5
      repeat 3 { print "Hip hip hooray" }
      while len($tags) < 5 { $tags.push("more") }

  Functions give back their last line:

      fn double($n) { $n * 2 }
      fn greet($who = "you", $loud = false) {
        $text = "Hi {$who}"
        $loud ? $text.upper : $text
      }
      print greet("Ada", loud: true)

  Anything built in works after a dot. For lists, say what you want from each
  one with `.field`, or write a small function with `=>`:

      $people = [{ name: "Ada", age: 36 }, { name: "Alan", age: 41 }]
      print $people.map(.name).join(", ")
      print $people.filter(.age > 40).first.name
      print $people.sort(.age, "desc").map($p => $p.name.upper)
      print $people.group_by(.age).keys

  Missing things:

      print $user.nickname ?? "no nickname"  # use this if it's null
      print $user.boss?.name                 # null, not an error
      $both = [...$tags, "extra"]            # copy one into another

  What people type is a number when it looks like one:

      $age = ask "How old are you?"
      print "Next year you'll be {$age + 1}."

  When things go wrong:

      try { throw "Oops" } catch $problem { print $problem }

  Everything built in, by what it's for (`rebecca chill sort` explains one):

    Text     len upper lower capitalize title_case trim split join words
             lines contains replace starts_with ends_with slice truncate
             slug repeat str
    Numbers  num int round floor ceil abs min max clamp sqrt pow percent
             money plural random
    Lists    push pop insert remove first last take skip slice sort reverse
             shuffle unique map filter reject find find_index index_of any
             all count each reduce sum avg min max min_by max_by group_by
             chunk zip flatten compact pick
    Records  keys values has merge
    Time     now date ago wait
    Files    read_file write_file file_exists json parse_json
    Other    print ask debug type env token

  Old habits still work: IO_PrintLineEx, str_len and arrayLength are here
  too. We're not monsters.


  PAGES

      get "/" {
        page "Home" {
          hero "Welcome", "A few words about this place." {
            button "Start", to: "/signup"
          }
          "A string on its own line is a paragraph."
          columns 3 {
            for $post in Post.latest(6) {
              card {
                subheading $post.title
                muted ago($post.created_at)
                link "Read", to: "/posts/{$post.id}"
              }
            }
          }
        }
      }

    Words    heading subheading text muted small strong code quote badge
             alert empty
    Layout   page section hero card box row columns grid stack center narrow
             spacer divider details popup live
    Things   link button image table list item stat avatar progress
             chart markdown pagination
    Forms    form field textarea checkbox select submit

  Charts draw themselves from whatever you have:

      page "Numbers" {
        chart { Mon: 3, Tue: 5, Wed: 2 }, title: "Cakes sold"
        chart Post, count: .mood                         # how many of each
        chart Post, count: .created_at, type: "line"     # how many each day
        chart Bake, x: .name, y: .price, unit: "$"
        chart $sales, x: "month", y: ["cakes", "bread"]  # two lines or bars
      }

  They're columns, bars, a line or an area, whichever fits, unless you say so
  with `type:`. Point at one to see its numbers.

  `markdown $post.body` shows text with **bold**, # titles, - lists, tables
  and [links](/). It's safe for text that strangers wrote.

  Tell search engines and shared links what a page is about:

      page "Lemon cake", description: "Ready in 40 minutes.", image: "/public/cake.jpg" {
        "..."
      }

  `app { description: "..." }` is for every page that doesn't say, and
  `app { language: "es" }` says what language your site is in.

  Make your own out of them. `children` is whatever goes in the block:

      fn panel($title) {
        card {
          heading $title
          children
        }
      }
      get "/about" {
        panel "About us" { "We bake." }
      }

  Your app's name, and links in its top bar:

      app { name: "Blog", footer: "Made at home" }
      nav "Posts", "/posts"


  LOOKS

  Pages look good with nothing at all. To change everything at once, pick a
  theme, change a few things about one, or do both:

      theme sunset

      theme {
        color: green
        background: cream
        radius: 20
        font: serif
        dark { background: #101510 }
      }

  Themes: plain paper midnight candy terminal forest sunset seaside mono neon.

  To change one kind of thing, style it. To have a special one, name it with a
  dot, and use it with the same dot:

      style card {
        padding: 24
        hover { lift: 4 }
      }
      style card.special {
        background: gradient(pink, orange)
        heading { size: 40 }
        phone { padding: 12 }
      }
      get "/sale" {
        card.special { heading "Half price" }
        card padding: 40 { "Or change just this one." }
      }

  Sizes are in pixels unless you say so (50%, 2rem). Colors have names, shades
  (blue.light, blue.dark, blue.soft) and codes (#ff3366). Text on a colored
  background turns light or dark by itself so it stays readable. When two
  styles disagree, the later one wins, and that's the only rule.

    When     hover focus pressed disabled open first last odd even
    Where    phone tablet desktop dark light print
    Ready    ghost soft solid glass plain success warning danger big small
             wide full center between end tight roomy

      button.ghost "Cancel", to: "/"
      row.between {
        "Left"
        "Right"
      }

  Things can move, too:

      animation hop {
        50% { move: 0 -10 }
      }
      style badge.new { animate: hop 1s loop }

  A misspelled style is an error with a suggestion, never a mystery. Run
  `rebecca styles` for every property with examples, or ask about one, like
  `rebecca styles padding`.


  ADDRESSES AND FORMS

      get "/posts/:id" {                     # :id arrives as $id
        "Post number $id"
      }
      post "/contact" {                      # what was typed is in $form
        print $form.email
        redirect "/", "Thanks! We'll write back."
      }
      get "/contact" {
        form "/contact" {
          field "email", "Your email", type: "email"
          textarea "message"
          select "topic", options: ["Cake", "Bread"]
          checkbox "news", "Send me news"
          submit "Send"
        }
      }

  A `field "age", type: "number"` arrives as a number, ready to add up. Text
  that says a number works with `-`, `*`, `/` and `<`, and `5 == "5"`.

  Also $query (the ?a=b part), $params (all of it) and $files (uploads). Also
  put, patch and delete. In a route you can use redirect, flash "Hi",
  status 422, not_found(), save_upload($files.photo) and json($value).

  A button can send a form by itself:

      button "Like", post: "/posts/1/like"

  Every form carries a hidden security token, and anything sent without one is
  refused. All text is escaped. You don't have to do anything for either.


  DATA

      model Post {
        title: text required
        slug: text unique
        body: longtext
        mood: choice("happy", "grumpy") = "happy"
        live: bool
        likes: number = 0
        author: User                         # points at another model
      }

  Types are text, longtext, number, bool, email, password, date, url, choice,
  or a model. Then:

      $post = Post.create title: "Hi", body: "First!"
      $post.update likes: $post.likes + 1
      $post.title = "Hello"
      $post.save()
      $post.delete()

      print Post.all().map(.title)
      print Post.find(1)?.title
      print Post.find_by("slug", "hi")
      print Post.where({ live: true })
      print Post.where(.likes > 10)
      print Post.search("title", "cake")
      print Post.order_by("likes", "desc")
      print Post.latest(5), Post.first, Post.last, Post.count

  $post.author is the whole User, and $user.posts is every post of theirs.

  A form can make itself from a model. If something doesn't fit, .errors says
  what, and the same form shows it next to the right field:

      get "/write" {
        page "Write" { form Post, to: "/write" }
      }
      post "/write" {
        $post = Post.create($form)
        if $post.errors {
          page "Write" { form Post, to: "/write", record: $post }
          return
        }
        redirect "/posts/{$post.id}", "Posted."
      }

  Or let `resource Post` write all of that. Your own routes win over the ones
  it makes, so you can replace them one at a time.


  LIVE PAGES

  Whatever is in a `live` block keeps itself up to date. When anybody changes
  something, everybody looking at the page sees it. This is a whole chat:

      model Message {
        name: text required
        text: text required
      }
      get "/" {
        page "Chat" {
          live {
            for $m in Message.latest(20) { text "{$m.name}: {$m.text}" }
          }
          form Message, to: "/say"
        }
      }
      post "/say" {
        Message.create $form
        redirect "/"
      }

  Nobody loses what they were typing, and the page stays where it was.


  AGAIN AND AGAIN

      every 10 minutes { print "Still here" }
      every day at "9:00" { Post.where({ mood: "grumpy" }).each(.delete) }

  This runs by itself while the app does. It goes by the clock, so `every hour`
  is on the hour, days start at midnight and weeks on Monday, all in UTC. If
  one goes wrong you see why in the terminal, and the app carries on.


  LOGIN

      auth

  Now there's /signup, /login, /logout and a User model. Then use:

      get "/me" {
        require_login()                      # visitors log in first
        "Hello, {current_user().email}"
      }
      get "/hi" {
        if logged_in() { "Welcome back" } else { "Hi, stranger" }
      }

  Give a model `owner: User` and its `resource` pages let everyone look but
  only the owner change things. Without one, anybody can change anything.

  Passwords are hashed with PBKDF2-SHA256 (210,000 rounds), sessions are
  HttpOnly cookies, and pages ship with a strict security policy. The only
  JavaScript a finished app sends is a small script on pages with a `live`
  block, and those pages work without it too.


  TESTS

  Put them in any file. Each one starts with an empty database of its own:

      test "people can write to us" {
        $page = send "/contact", { email: "ada@example.com" }
        expect $page.path == "/"
        expect "Thanks" in $page.text
        expect visit("/nowhere").status == 404
      }

  `log_in($user)` makes the rest of a test happen as that person.


  PUT IT ONLINE

      rebecca build

  This runs your tests and makes one program, build/blog, with your whole app
  in it. Copy it to a server and start it there. Nothing to install:

      ./blog --public

  Its data is in blog-data, next to it, and stays there when you copy a newer
  version over the old one. `--port 80` picks a port, and so does PORT, which
  many hosts set for you. For https, use a host that adds it, or put Caddy in
  front. It runs on the same kind of computer that built it, and building on a
  Mac doesn't work yet.

  Or copy the folder, and use `rebecca serve --prod --public`. `--prod` keeps
  error details to yourself.


  WHEN IT BREAKS

  Errors point at the exact spot and usually know what you meant:

      error app.rebecca:12:9: `$totl` hasn't been set yet.
        12 |   print $totl
           |         ^^^^^
           hint: Did you mean `$total`?

  `debug $x` shows a value in the terminal and on the page. `rebecca check
  file.rebecca` looks for mistakes without running anything.


  THE EDITOR (`rebecca edit`)

      Tab         finish the word, or fill in a snippet
      K           what's this word?
      Ctrl-B      the file tree (Enter opens, a/A/r/d manage)
      Ctrl-P      find a file by typing part of its name
      Ctrl-J      the panel below: Output, Problems, Routes, DB
      F2-F5       go to Problems, Routes, DB, or Run
      gt / gT     next and previous tab
      ]d / [d     next and previous problem (:help has every key)

  In VS Code you get the same help, colors and completions, with a swatch
  next to every color.

  Now go build something, and let them keep hating it.

