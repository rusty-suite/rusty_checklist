// Rusty Checklist : script de la vue web (le seul script des pages, CSP stricte).
// Liste : clic sur une case = état suivant, note enregistrée à la frappe (avec un court
// délai), modifications des autres personnes reçues en direct. Le texte n'est jamais
// inséré comme HTML (textContent / value uniquement).
//
// Modèle rempli sans droit de le changer : la première modification crée la copie
// personnelle côté serveur (réponse « moved ») ; la page continue alors sur la copie, et
// toutes les modifications suivantes y sont enregistrées automatiquement.
(function () {
  "use strict";
  var head = document.querySelector(".listhead");
  if (!head) return;
  var path = head.getAttribute("data-path");
  var canFill = head.getAttribute("data-fill") === "true";
  var csrfMeta = document.querySelector('meta[name="csrf"]');
  var csrf = csrfMeta ? csrfMeta.getAttribute("content") : "";
  var ORDER = { task: ["todo", "progress", "done", "cancel"], choice: ["todo", "ok", "nok"] };
  var events = null;
  var statusEl = document.getElementById("status");
  var lostTimer = null;

  // Bandeau d'état, en texte clair : connexion perdue, session expirée, modification
  // refusée. Rien n'est affiché pour une coupure de quelques secondes (reconnexion).
  function showStatus(kind) {
    if (!statusEl) return;
    statusEl.textContent = head.getAttribute("data-msg-" + kind) || "";
    statusEl.className = "status " + kind;
    statusEl.hidden = false;
  }
  function clearStatus() {
    clearTimeout(lostTimer);
    lostTimer = null;
    if (statusEl) statusEl.hidden = true;
  }
  function connectionLost() {
    if (lostTimer) return;
    lostTimer = setTimeout(function () { showStatus("offline"); }, 4000);
  }
  // Les envois partent l'un après l'autre : la première modification d'un modèle crée la
  // copie, les suivantes doivent attendre son adresse (sinon deux copies).
  var queue = Promise.resolve();

  function send(line, data) {
    queue = queue.then(function () {
      data.path = path;
      data.line = line;
      return fetch("/api/edit", {
        method: "POST",
        credentials: "same-origin",
        headers: { "Content-Type": "application/json", "X-CSRF": csrf },
        body: JSON.stringify(data)
      }).then(function (r) {
        if (r.status === 401) { showStatus("session"); return null; }
        if (r.status === 403) { showStatus("refused"); return null; }
        if (!r.ok) { showStatus("error"); return null; }
        return r.json();
      }).then(function (change) {
        if (!change) return;
        if (change.moved) moveTo(change.moved);
        apply(change);
        clearStatus();
      }).catch(function () {
        showStatus("offline");
      });
    });
    return queue;
  }

  // Adresse d'une liste (chaque segment encodé, « ~ » gardé).
  function listUrl(p) {
    return "/l/" + p.split("/").map(function (s) { return s === "~" ? s : encodeURIComponent(s); }).join("/");
  }

  // La copie personnelle vient d'être créée : la page la suit (adresse, bandeau, direct).
  function moveTo(copy) {
    path = copy;
    head.setAttribute("data-path", copy);
    head.setAttribute("data-copy", "false");
    if (window.history && history.replaceState) history.replaceState(null, "", listUrl(copy));
    var explain = head.querySelector(".explain");
    if (explain) explain.textContent = head.getAttribute("data-copied");
    var badge = head.querySelector(".badge");
    if (badge) {
      badge.className = "badge mine";
      badge.textContent = head.getAttribute("data-badge");
    }
    // « Utiliser ce modèle » n'a plus d'objet : la copie existe.
    var use = head.querySelector('form[action="/api/use"]');
    if (use) use.remove();
    listen();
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
  }

  if (canFill) {
    document.querySelectorAll(".item .box").forEach(function (box) {
      box.addEventListener("click", function () {
        var el = box.closest(".item");
        var kind = el.classList.contains("choice") ? "choice" : "task";
        var order = ORDER[kind];
        var next = order[(order.indexOf(box.getAttribute("data-state")) + 1) % order.length];
        // Affiché tout de suite ; la réponse du serveur confirme.
        box.setAttribute("data-state", next);
        el.setAttribute("data-state", next);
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

  // Modifications des autres personnes, en direct (sur la liste affichée).
  function listen() {
    if (!window.EventSource) return;
    if (events) events.close();
    events = new EventSource("/api/events?path=" + encodeURIComponent(path));
    events.onmessage = function (e) {
      try { apply(JSON.parse(e.data)); } catch (err) { /* message ignoré */ }
    };
    events.onerror = connectionLost;
    events.onopen = clearStatus;
  }
  listen();
})();
