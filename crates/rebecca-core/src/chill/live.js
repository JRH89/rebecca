// Sent only with pages that have a `live { ... }` block. It keeps those blocks up to date, and
// sends the page's forms without loading it again. Everything still works without it.
(() => {
  const HEADER = "X-Rebecca-Live";
  let version = document.currentScript.dataset.version;
  let waiting = new AbortController();

  const pause = (ms) => new Promise((done) => setTimeout(done, ms));
  const parse = (html) => new DOMParser().parseFromString(html, "text/html");
  const liveParts = (root) => [...root.querySelectorAll("[data-live]")];
  const attribute = (node, name) => node.getAttribute?.(name) ?? "";
  const alike = (a, b) =>
    a.nodeName === b.nodeName &&
    ["id", "name", "type"].every((name) => attribute(a, name) === attribute(b, name));

  // Make `old` look like `fresh`, touching only what differs. What people are typing, have
  // scrolled to or have opened stays as it is.
  const update = (old, fresh) => {
    if (old.nodeType !== Node.ELEMENT_NODE) {
      if (old.data !== fresh.data) old.data = fresh.data;
      return;
    }
    for (const { name } of [...old.attributes]) {
      if (!fresh.hasAttribute(name) && name !== "open") old.removeAttribute(name);
    }
    for (const { name, value } of [...fresh.attributes]) {
      if (old.getAttribute(name) !== value) old.setAttribute(name, value);
    }
    const before = [...old.childNodes];
    const after = [...fresh.childNodes];
    while (before.length && after.length && before[0].isEqualNode(after[0])) {
      before.shift();
      after.shift();
    }
    let next = null;
    while (before.length && after.length && before.at(-1).isEqualNode(after.at(-1))) {
      next = before.pop();
      after.pop();
    }
    after.forEach((node, i) => {
      const there = before[i];
      if (!there) old.insertBefore(node, next);
      else if (alike(there, node)) update(there, node);
      else there.replaceWith(node);
    });
    before.slice(after.length).forEach((node) => node.remove());
  };

  const updateParts = (page) => {
    const mine = liveParts(document);
    const theirs = liveParts(page);
    if (mine.length !== theirs.length) return update(document.body, page.body);
    mine.forEach((part, i) => part.isConnected && update(part, theirs[i]));
  };

  const watch = async () => {
    for (;;) {
      if (document.hidden) {
        await new Promise((done) =>
          document.addEventListener("visibilitychange", done, { once: true }),
        );
        continue;
      }
      waiting = new AbortController();
      const asked = version;
      const started = Date.now();
      try {
        // The answer comes when something has changed, or after a while.
        const reply = await fetch(location.href, {
          headers: { [HEADER]: asked },
          signal: waiting.signal,
        });
        const html = await reply.text();
        // A form was sent in the meantime, and the page is newer than this.
        if (asked !== version) continue;
        const now = reply.headers.get(HEADER);
        if (reply.redirected || (reply.status === 200 && !now)) return location.reload();
        if (!reply.ok || reply.status === 204) await pause(5000);
        else {
          version = now;
          updateParts(parse(html));
          // Too many people are waiting already, so look in now and then instead.
          if (now === asked && Date.now() - started < 1000) await pause(5000);
        }
      } catch {
        if (!waiting.signal.aborted) await pause(2000);
      }
    }
  };
  document.addEventListener("visibilitychange", () => document.hidden && waiting.abort());

  const send = async (form, button) => {
    const data = new FormData(form, button);
    const upload = attribute(form, "enctype") === "multipart/form-data";
    const reply = await fetch(attribute(form, "action") || location.href, {
      method: "POST",
      headers: { [HEADER]: "send" },
      body: upload ? data : new URLSearchParams(data),
    });
    const to = reply.headers.get("X-Rebecca-Go");
    if (to === null) {
      // No redirect: this is the page to show, usually the form with what's wrong with it.
      return update(document.body, parse(await reply.text()).body);
    }
    const there = new URL(to, location.href);
    if (there.pathname + there.search !== location.pathname + location.search) {
      location.href = there.href;
      return;
    }
    const page = await fetch(location.href);
    if (!page.ok || !page.headers.get(HEADER)) return location.reload();
    version = page.headers.get(HEADER);
    update(document.body, parse(await page.text()).body);
    form.reset();
    form.closest("[popover]")?.hidePopover();
    if (there.hash) location.hash = there.hash;
    // "Saved." is no use to someone who can't see it.
    else document.querySelector("main > .alert:first-child")?.scrollIntoView({ block: "center" });
  };

  document.addEventListener("submit", async (event) => {
    const form = event.target;
    if (attribute(form, "method").toLowerCase() !== "post") return;
    event.preventDefault();
    if (form.dataset.sending) return;
    form.dataset.sending = "yes";
    try {
      await send(form, event.submitter);
    } catch {
      form.submit();
    } finally {
      delete form.dataset.sending;
    }
  });

  watch();
})();
