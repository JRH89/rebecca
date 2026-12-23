
  ✦ So you found it.

  Rebecca has a second mode. Put this on the first line of a file:

      #define CHILL

  and everything you were warned about goes away. No header guards, no
  package, no AbstractSingletonBean, no compile ceremony. One kind of null.
  `==` means equal. Strings start at 0. `0.1 + 0.2 == 0.3`. And it builds
  whole websites: pages, forms, a database and logins, with no HTML, CSS or
  JavaScript. Don't tell everyone.


  START AN APP

      rebecca new blog               a new app in ./blog
      cd blog
      rebecca serve                  http://127.0.0.1:3000, reloads on save
      rebecca edit                   the editor (vim keys, :help inside)

      rebecca generate auth                                     login + signup
      rebecca generate resource Post title:text:required body:longtext
      rebecca generate model Tag name:text:unique
      rebecca generate page About
      rebecca routes                 every route and where it lives
      rebecca db                     what's in the database

  An app is app.rebecca plus any .rebecca files in app/. Files in public/
  are served at /public/... Data lives in db/app.log. Run `rebecca serve
  --prod` to hide error details from visitors.


  THE LANGUAGE

      $name = "Rebecca"                       variables start with $
      $tags = ["fast", "chill"]               lists, from 0
      $user = { name: "Ada", age: 36 }        records
      print("Hi {$user.name}!")               {...} inside strings

      if $age >= 18 and not $banned { ... } else if ... { } else { }
      unless $ok { ... }
      for $tag in $tags { ... }               for $i, $tag in $tags
      while $n > 0 { $n -= 1 }

      fn greet($who) { return "Hi " + $who }
      $double = fn($x) { return $x * 2 }
      try { throw "oops" } catch $err { print($err) }
      import "helpers.rebecca"

      $tags.map(fn($t) { return upper($t) })  any built-in works as a method:
      $tags.join(", ")                        $x.f(a) is f($x, a)

  Text: len upper lower trim split join contains replace starts_with
        ends_with slice truncate slug plural money str num int
  Lists: push pop first last sort sort_by reverse unique map filter find
         count any all sum avg min max range keys values has
  Other: now date ago random pick token json env type debug print
         read_file write_file file_exists

  Old habits still work: IO_PrintLineEx, str_len and arrayLength are
  aliases. We're not monsters.


  PAGES

      get "/" {
        page("Home") {
          hero("Welcome", "A tagline") {
            button("Start", "/signup")
          }
          grid {
            for $post in Post.latest(6) {
              card {
                subheading($post.title)
                muted(ago($post.created_at))
                link("Read", "/posts/{$post.id}")
              }
            }
          }
        }
      }

  Elements: page heading subheading text muted small strong code quote
            card grid row stack box list item badge alert empty stat
            avatar link button image table divider spacer section hero progress
  Forms:    form field textarea checkbox select submit

  Everything is escaped and styled for you. Pick a color with
  app({ name: "Blog", color: "ocean" }): purple blue ocean green orange
  pink red ink, or any "#hex". Add top-bar links with nav("Posts", "/posts").


  ROUTES AND FORMS

      get "/posts/:id" { ... }       :id arrives as $id
      post "/posts" { ... }          the form arrives as $form
      put "/posts/:id" { ... }       also patch and delete (via _method or HTTP)
      delete "/posts/:id" { ... }

  Also $query (the ?a=b part), $params (everything), and $files (uploads).
  Inside a route: redirect("/x", "Saved."), flash("Hi"), status(422),
  not_found(), save_upload($files.photo), and json($value) for an API.
  POST/PUT/PATCH routes accept both HTML forms and `application/json`.

  Forms accept optional `"put"`, `"patch"`, `"delete"`, or `"multipart"`:
      form("/posts/1", "delete") { submit("Delete", "danger") }
      form("/upload", "multipart") { field("photo", "Photo", "file"); submit("Upload") }

  Every browser form gets a hidden security token automatically, and posts
  without one are refused.


  DATA

      model Post {
        title: text required
        body: longtext
        published: bool
        likes: number
        author: User                 points at another model
      }

  Types: text longtext number bool email password date url, or a model.
  Options: required unique.

      Post.all()  Post.latest(10)  Post.count()  Post.first()  Post.last()
      Post.find($id)  Post.find_by("title", "Hi")  Post.where({ published: true })
      Post.paginate($page, 10)  Post.search("title", $q)  Post.order_by("likes", "desc")
      pagination($p, "/posts")       renders Previous / Page X of Y / Next
      $post = Post.create($form)     only real fields are kept, text from
      Post.update($id, $form)        forms becomes numbers and bools, and
      Post.delete($id)               password fields are hashed

  If it didn't save, $post.errors says why, field by field, and
  form(Post, "/posts", $post) shows the errors next to the fields:

      post "/posts" {
        $post = Post.create($form)
        if $post.errors {
          page("New post") { form(Post, "/posts", $post) }
          return
        }
        redirect("/posts/{$post.id}", "Created.")
      }

  $post.author gives you the whole User record.


  LOGIN

  Put `auth` on its own line. You get /signup, /login, /logout and a User
  model (email + password, add your own fields to it). Then:

      require_login()                sends visitors to /login and back
      current_user()                 the logged-in user, or null
      logged_in()
      $form.author = current_user()  then Post.create($form)

  Passwords are hashed with PBKDF2-SHA256 (210,000 rounds), sessions are
  HttpOnly cookies, and pages ship with a strict security policy. There's
  no JavaScript to worry about because there is no JavaScript.


  DEBUGGING

  Errors point at the exact spot and usually say what you meant:

      error app.rebecca:12:9: `$totl` hasn't been set yet.
        12 |   print($totl)
           |         ^^^^^
           hint: Did you mean `$total`?

  In the browser, errors show the same thing (in dev). debug($x) prints a
  value to the server log and shows it on the page. `rebecca check file`
  checks without running.

  THE TUI IDE (`rebecca edit`)

      Ctrl-B      toggle left file tree sidebar (j/k, Enter open, a/A/r/d manage)
      Ctrl-P      fuzzy file finder across the workspace
      gt / gT     switch open buffer tabs (:bn :bp :bd, or click tabs with mouse)
      Ctrl-J      toggle/focus bottom IDE panel (Output / Problems / Routes / DB)
      F2-F5       jump to Problems (F2), Routes (F3), DB (F4), or Run (F5)
      ]d / [d     jump to next/previous problem (:help inside for full keys)

  Now go build something, and let them keep hating it.

