// Rusty Checklist : script de la vue web (le seul script des pages, CSP stricte).
// Liste : clic sur une case = état suivant, note enregistrée à la frappe (avec un court
// délai), modifications des autres personnes reçues en direct. Le texte n'est jamais
// inséré comme HTML (textContent / value uniquement).
(function () {
  "use strict";
  var head = document.querySelector(".listhead");
  if (!head) return;
  var path = head.getAttribute("data-path");
  var canFill = head.getAttribute("data-fill") === "true";
  var csrfMeta = document.querySelector('meta[name="csrf"]');
  var csrf = csrfMeta ? csrfMeta.getAttribute("content") : "";
  var ORDER = { task: ["todo", "progress", "done", "cancel"], choice: ["todo", "ok", "nok"] };

  function send(line, data) {
    data.path = path;
    data.line = line;
    return fetch("/api/edit", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json", "X-CSRF": csrf },
      body: JSON.stringify(data)
    }).then(function (r) {
      if (!r.ok) throw new Error(r.status);
      return r.json();
    }).then(apply).catch(function () {
      document.body.classList.add("offline");
    });
  }

  function row(line) {
    return document.querySelector('.item[data-line="' + Number(line) + '"]');
  }

  // Applique un état reçu (réponse du serveur ou modification d'une autre personne).
  function apply(change) {
    var el = row(change.line);
    if (!el) return;
    el.setAttribute("data-state", change.state);
    var box = el.querySelector(".box");
    if (box) box.setAttribute("data-state", change.state);
    var note = el.querySelector(".note");
    if (note && document.activeElement !== note) note.value = change.note;
    document.body.classList.remove("offline");
  }

  if (canFill) {
    document.querySelectorAll(".item .box").forEach(function (box) {
      box.addEventListener("click", function () {
        var el = box.closest(".item");
        var kind = el.classList.contains("choice") ? "choice" : "task";
        var order = ORDER[kind];
        var next = order[(order.indexOf(box.getAttribute("data-state")) + 1) % order.length];
        send(el.getAttribute("data-line"), { state: next });
      });
    });
    document.querySelectorAll(".item .note").forEach(function (input) {
      var timer = null;
      input.addEventListener("input", function () {
        clearTimeout(timer);
        timer = setTimeout(function () {
          send(input.closest(".item").getAttribute("data-line"), { note: input.value });
        }, 600);
      });
    });
  }

  // Modifications des autres personnes, en direct.
  if (window.EventSource) {
    var events = new EventSource("/api/events?path=" + encodeURIComponent(path));
    events.onmessage = function (e) {
      try { apply(JSON.parse(e.data)); } catch (err) { /* message ignoré */ }
    };
    events.onerror = function () { document.body.classList.add("offline"); };
    events.onopen = function () { document.body.classList.remove("offline"); };
  }
})();
