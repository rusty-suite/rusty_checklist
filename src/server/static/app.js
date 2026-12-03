// Rusty Checklist : script de la vue web (le seul script des pages, CSP stricte).
// Liste : clic sur une case = état suivant, note enregistrée à la frappe (avec un court
// délai), modifications des autres personnes reçues en direct. Le texte n'est jamais
// inséré comme HTML (textContent / value uniquement).
//
// Enregistrement : chaque modification part dans l'ordre ; l'état est affiché
// (« Enregistrement… », « Enregistré », « Non enregistré » et la raison en clair). Une
// coupure réseau ou un fichier verrouillé sur le serveur est réessayé automatiquement.
// Une note en cours de frappe est envoyée avant de quitter la page.
//
// Modèle : la première modification crée la copie personnelle côté serveur (réponse
// « moved ») ; la page continue alors sur la copie.
(function () {
  "use strict";
  var head = document.querySelector(".listhead");
  if (!head) return;
  var path = head.getAttribute("data-path");
  var canFill = head.getAttribute("data-fill") === "true";
  var csrfMeta = document.querySelector('meta[name="csrf"]');
  var csrf = csrfMeta ? csrfMeta.getAttribute("content") : "";
  var ORDER = { task: ["todo", "progress", "done", "cancel"], choice: ["todo", "ok", "nok"] };
  // Raisons réessayées automatiquement (passagères), avec l'attente avant chaque essai.
  var RETRY = { offline: true, locked: true, error: true };
  var DELAYS = [1000, 3000, 8000];
  var events = null;
  var statusEl = document.getElementById("status");
  var saveEl = document.getElementById("save-state");
  var lostTimer = null;
  var pendingNotes = {};
  // Les envois partent l'un après l'autre : la première modification d'un modèle crée la
  // copie, les suivantes doivent attendre son adresse (sinon deux copies).
  var queue = Promise.resolve();

  function msg(kind) {
    return head.getAttribute("data-msg-" + kind) || "";
  }

  // Bandeau d'état en texte clair. Une coupure de quelques secondes n'affiche rien.
  function showStatus(kind) {
    if (!statusEl) return;
    statusEl.textContent = msg(kind);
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

  // Indicateur d'enregistrement sous la progression.
  function saveState(kind) {
    if (!saveEl) return;
    var text = msg(kind);
    if (kind === "saved") {
      var d = new Date();
      text += " · " + ("0" + d.getHours()).slice(-2) + ":" + ("0" + d.getMinutes()).slice(-2) + ":" + ("0" + d.getSeconds()).slice(-2);
    }
    saveEl.textContent = text;
    saveEl.className = "save-state " + kind;
  }

  function wait(ms) {
    return new Promise(function (resolve) { setTimeout(resolve, ms); });
  }

  // Un envoi : renvoie la modification enregistrée, ou une erreur portant sa raison.
  function post(body) {
    return fetch("/api/edit", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json", "X-CSRF": csrf },
      body: JSON.stringify(body)
    }).then(function (r) {
      if (r.ok) return r.json();
      return r.json().catch(function () { return {}; }).then(function (j) {
        var reason = j && j.error ? j.error : (r.status === 401 ? "session" : r.status === 403 ? "refused" : "error");
        throw { reason: reason };
      });
    }, function () {
      throw { reason: "offline" };
    });
  }

  // Envoi avec nouveaux essais pour une raison passagère.
  function attempt(body, n) {
    return post(body).catch(function (e) {
      var reason = (e && e.reason) || "error";
      if (RETRY[reason] && n < DELAYS.length) {
        saveState("retry");
        showStatus(reason);
        return wait(DELAYS[n]).then(function () { return attempt(body, n + 1); });
      }
      throw e;
    });
  }

  function send(line, data) {
    queue = queue.then(function () {
      data.path = path;
      data.line = Number(line);
      saveState("saving");
      return attempt(data, 0).then(function (change) {
        if (change.moved) moveTo(change.moved);
        apply(change);
        clearStatus();
        saveState("saved");
      }).catch(function (e) {
        saveState("unsaved");
        showStatus((e && e.reason) || "error");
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
    // « Utiliser ce modèle » et « Créer une liste partagée » n'ont plus d'objet ici.
    ["/api/use", "/api/share"].forEach(function (a) {
      var f = head.querySelector('form[action="' + a + '"]');
      if (f) f.remove();
    });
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

  // Note en attente (délai de frappe) : envoyée tout de suite.
  function flushNote(input) {
    var line = input.closest(".item").getAttribute("data-line");
    if (!pendingNotes[line]) return;
    clearTimeout(pendingNotes[line]);
    delete pendingNotes[line];
    send(line, { note: input.value });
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
      input.addEventListener("input", function () {
        var line = input.closest(".item").getAttribute("data-line");
        clearTimeout(pendingNotes[line]);
        saveState("saving");
        pendingNotes[line] = setTimeout(function () {
          delete pendingNotes[line];
          send(line, { note: input.value });
        }, 600);
      });
      // Quitter le champ envoie la note sans attendre.
      input.addEventListener("blur", function () { flushNote(input); });
    });
    // Quitter la page : les notes encore en attente partent (requête gardée par le navigateur).
    window.addEventListener("pagehide", function () {
      Object.keys(pendingNotes).forEach(function (line) {
        clearTimeout(pendingNotes[line]);
        var item = row(line);
        var input = item && item.querySelector(".note");
        if (!input) return;
        fetch("/api/edit", {
          method: "POST",
          credentials: "same-origin",
          keepalive: true,
          headers: { "Content-Type": "application/json", "X-CSRF": csrf },
          body: JSON.stringify({ path: path, line: Number(line), note: input.value })
        });
      });
      pendingNotes = {};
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
