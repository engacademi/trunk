const flows = TRUNK_FLOWS;
const byId = new Map(flows.map((f) => [f.id, f]));
const esc = (value) =>
  String(value ?? "").replace(
    /[&<>"']/g,
    (c) =>
      ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[
        c
      ],
  );
const sidebar = document.querySelector(".sidebar"),
  content = document.querySelector("#content");
const projects = [
  {
    name: "Mounting flange",
    slug: "mounting-flange",
    stream: "Mechanical CAD",
    role: "Owner",
    entry: "geometry",
  },
  {
    name: "Instrument front end",
    slug: "instrument-front-end",
    stream: "Electrical",
    role: "Editor",
    entry: "schematic",
  },
  {
    name: "Counter timing",
    slug: "counter-timing",
    stream: "Digital logic",
    role: "Viewer",
    entry: "digital",
  },
];
let current = projects[0],
  signedIn = sessionStorage.getItem("trunk-preview-session") !== "signed-out";
let branch = "wide-bore",
  dispose,
  staged = new Set(),
  history = ["Widen the bore", "Save the baseline"];
const files = [
  "designs/flange.obj",
  "designs/filter.easim.json",
  "results/section.csv",
];
function go(id) {
  if (location.hash === "#" + id) route();
  else location.hash = id;
}
function actions(space, f) {
  return (
    '<label class="action-switch"><span>Action</span><select id="action-picker" aria-label="Workspace action">' +
    space.actions
      .map(
        (id) =>
          '<option value="' +
          id +
          '" ' +
          (id === f.id ? "selected" : "") +
          ">" +
          esc(byId.get(id).title) +
          "</option>",
      )
      .join("") +
    "</select></label>"
  );
}
function navigation(space, flow) {
  sidebar.innerHTML =
    '<header class="project"><h2>' +
    esc(space.id === "projects" ? "Eng Academi" : current.name) +
    "</h2><code>" +
    esc(space.id === "projects" ? "Project workspace" : current.slug) +
    '</code></header><select id="mobile-workspace" aria-label="Choose workspace">' +
    spaces
      .map(
        (s) =>
          '<option value="' +
          s.entry +
          '" ' +
          (s === space ? "selected" : "") +
          ">" +
          s.title +
          "</option>",
      )
      .join("") +
    '</select><nav class="rail-list" aria-label="Workspaces">' +
    spaces
      .map(
        (s) =>
          '<a href="#' +
          s.entry +
          '"' +
          (s === space ? ' aria-current="page"' : "") +
          ">" +
          s.title +
          "</a>",
      )
      .join("") +
    "</nav>" +
    (space.id === "compare"
      ? '<h3 class="rail-caption">Changed files</h3><div class="object-links">' +
        [
          ["geometry", "flange.obj"],
          ["schematic", "filter.easim.json"],
          ["curves", "section.csv"],
        ]
          .map(
            ([id, label]) =>
              '<a href="#' +
              id +
              '"' +
              (id === flow.id ? ' aria-current="page"' : "") +
              ">" +
              label +
              "</a>",
          )
          .join("") +
        "</div>"
      : "") +
    '<div class="account-foot"><div id="account-menu" hidden><a href="#open">My projects</a><button type="button" id="local-project">Open folder…</button><button type="button" id="logout">Sign out</button></div>' +
    '<button type="button" class="account-trigger" aria-expanded="false" aria-controls="account-menu"><b>AL</b><span>ari.lin</span><i>⌃</i></button></div>';
  document.querySelector("#mobile-workspace").onchange = (e) =>
    go(e.target.value);
  const trigger = sidebar.querySelector(".account-trigger"),
    menu = sidebar.querySelector("#account-menu");
  const close = () => {
    menu.hidden = true;
    trigger.setAttribute("aria-expanded", "false");
  };
  trigger.onclick = () => {
    menu.hidden = !menu.hidden;
    trigger.setAttribute("aria-expanded", String(!menu.hidden));
  };
  menu.querySelector("a").onclick = close;
  sidebar.querySelector("#local-project").onclick = () => {
    close();
    openLocal();
  };
  sidebar.querySelector("#logout").onclick = signOut;
}
document.addEventListener("click", (e) => {
  if (!e.target.closest(".account-foot")) {
    const menu = document.querySelector("#account-menu");
    if (menu) {
      menu.hidden = true;
      document
        .querySelector(".account-trigger")
        .setAttribute("aria-expanded", "false");
    }
  }
});
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    const menu = document.querySelector("#account-menu");
    if (menu && !menu.hidden) {
      menu.hidden = true;
      const trigger = document.querySelector(".account-trigger");
      trigger.setAttribute("aria-expanded", "false");
      trigger.focus();
    }
  }
});
function signOut() {
  sessionStorage.setItem("trunk-preview-session", "signed-out");
  signedIn = false;
  current = projects[0];
  go("sign-in");
}
function openLocal() {
  const picker = document.createElement("input");
  picker.type = "file";
  picker.webkitdirectory = true;
  picker.multiple = true;
  picker.onchange = () => {
    const name = picker.files[0]?.webkitRelativePath.split("/")[0];
    if (name) {
      current = { name, slug: "Local folder", entry: "geometry" };
      go("status");
    }
  };
  picker.click();
}
function signIn() {
  sidebar.innerHTML = '<header class="project"><h2>Eng Academi</h2></header>';
  content.innerHTML =
    '<div class="access-card panel"><h1>Sign in</h1><p>Offline account preview</p><div class="commit-strip"><button id="demo-login" class="primary">Continue as Ari Lin</button><a class="signup" href="https://www.engacademi.org/register" target="_blank" rel="noopener noreferrer">Sign up</a></div></div>';
  document.querySelector("#demo-login").onclick = () => {
    sessionStorage.removeItem("trunk-preview-session");
    signedIn = true;
    go("open");
  };
}
function projectHome() {
  return (
    '<div class="list-tools"><label class="search-field"><input type="search" id="project-search" class="library-search" aria-label="Search projects" placeholder="Find a project"></label><button id="browse" type="button">Open folder…</button></div>' +
    '<section class="project-list" aria-label="Website projects">' +
    projects
      .map(
        (p, i) =>
          '<button data-project="' +
          i +
          '"><span class="project-swatch s' +
          i +
          '">' +
          ["◇", "∿", "⌁"][i] +
          "</span><div><strong>" +
          p.name +
          "</strong><small>" +
          p.stream +
          "</small></div><span>" +
          p.role +
          "</span><b>→</b></button>",
      )
      .join("") +
    '<p id="empty-projects" hidden>No matching projects.</p></section>'
  );
}
function changesView() {
  return (
    '<section class="panel"><h2 class="section-label">Working changes</h2>' +
    files
      .map(
        (file) =>
          '<label class="file-check"><input type="checkbox" data-file="' +
          file +
          '" ' +
          (staged.has(file) ? "checked" : "") +
          "><span>" +
          file +
          "</span><small>Modified</small></label>",
      )
      .join("") +
    '<div class="commit-strip"><input id="message" aria-label="Commit message" placeholder="Commit message"><button id="quick-commit" class="primary">Commit staged</button></div></section>' +
    '<section class="history-strip"><h2>History</h2>' +
    history.map((t) => "<p>" + esc(t) + "</p>").join("") +
    "</section>"
  );
}
function branchBar() {
  const names=BranchMap.example.flatMap(r=>r.refs.filter(ref=>!ref.current).map(ref=>ref.name));
  return '<section class="branch-line"><span>Target</span><strong>main</strong><i>←</i><label>Source <select id="source">'+names.map(n=>'<option>'+esc(n)+'</option>').join('')+'</select></label><a class="bm-link" href="#branch-manage">Branch map</a></section>';
}
function table(rows) {
  return (
    '<table class="rows"><tbody>' +
    rows
      .map(
        ([label, ...values]) =>
          "<tr><th>" +
          esc(label) +
          "</th>" +
          values.map((v) => "<td>" + esc(v) + "</td>").join("") +
          "</tr>",
      )
      .join("") +
    "</tbody></table>"
  );
}
function actionLabel(id, label) {
  if (id !== "pull" && id !== "push") return esc(label);
  const rotate = id === "push" ? ' transform="rotate(180 10 10)"' : "";
  return '<span class="sync-command"><svg viewBox="0 0 20 20" aria-hidden="true" focusable="false"><path' +
    rotate + ' d="M10 3v10m-4-4 4 4 4-4M4 14v3h12v-3"/></svg><span>' +
    esc(label) + '</span></span>';
}
function tray(f) {
  const controls = f.fields
    .map(
      ([label, value, type = "text"]) =>
        '<label class="field-box"><span>' +
        esc(label) +
        '</span><input type="' +
        esc(type) +
        '" value="' +
        esc(value) +
        '" required></label>',
    )
    .join("");
  return (
    '<form id="inline-action" class="action-tray panel"><header class="panel-title"><h2>' +
    esc(f.title) +
    "</h2><small>" +
    esc(f.status) +
    '</small></header><div class="form-body">' +
    controls +
    (f.rows.length ? table(f.rows) : "") +
    (f.choice
      ? '<label class="field-box"><span>' +
        esc(f.choice[0]) +
        '</span><select id="choice">' +
        f.choice
          .slice(1)
          .map((t) => "<option>" + esc(t) + "</option>")
          .join("") +
        "</select></label>"
      : "") +
    (f.confirm
      ? '<label class="check"><input type="checkbox" required>' +
        esc(f.confirm) +
        "</label>"
      : "") +
    (!controls && !f.rows.length && !f.choice
      ? "<p>" + esc(f.goal) + "</p>"
      : "") +
    '</div><footer class="flow-actions"><button class="primary">' +
    actionLabel(f.id, f.action) +
    "</button></footer></form>"
  );
}
function compareView(f) {
  if (branch === "mesh-refine") return '<section class="panel bm-heading">No design specimen for this revision.</section>';
  if (["geometry", "schematic"].includes(f.id))
    return '<div id="interactive"></div>';
  if (f.id === "curves") return '<div id="csv-review"></div>';
  if (["digital", "one-sided"].includes(f.id))
    return (
      '<div class="panel"><div class="compare-pair">' +
      ["base", "new"]
        .map(
          (s, i) =>
            '<section class="revision"><h3>' +
            esc(i ? branch : "main") +
            '</h3><div class="board lightboard">' +
            (s === "base" && f.id === "one-sided"
              ? '<p class="absent">File absent</p>'
              : '<canvas data-figure="' +
                (f.id === "digital" ? "timing" : "curves") +
                '" data-side="' +
                s +
                '" aria-label="' +
                esc(f.title) +
                '"></canvas>') +
            "</div></section>",
        )
        .join("") +
      "</div></div>"
    );
  if (f.id === "text")
    return (
      '<div class="panel"><div class="compare-pair">' +
      ["1u", "2.2u"]
        .map(
          (v, i) =>
            '<section class="revision"><h3>' +
            esc(i ? branch : "main") +
            '</h3><pre class="netlist">C1 out 0 ' +
            v +
            "</pre></section>",
        )
        .join("") +
      "</div></div>"
    );
  return tray(f);
}
function presentation(space, f) {
  navigation(space, f);
  let body = "";
  const activeCompare = space.id === "compare",
    home = space.id === "projects" && f.id === "open";
  const primary =
    home ||
    f.id === "status" ||
    (activeCompare && !["units", "binary"].includes(f.id));
  if (space.id === "projects") body = projectHome();
  if (space.id === "changes") {
    const mapActive=["branch-manage","create-branch","switch"].includes(f.id);
    body = '<nav class="bm-worknav" aria-label="Working copy"><a href="#status" '+(!mapActive?'aria-current="page"':'')+'>Changes</a><a href="#branch-manage" '+(mapActive?'aria-current="page"':'')+'>Branch map</a></nav>' + (mapActive?'<section id="branch-map"></section>':changesView());
  }
  if (space.id === "compare")
    body =
      branchBar() +
      compareView(f) +
      '<div class="merge-foot"><a href="#merge" class="primary">Review merge →</a></div>';
  if (space.id === "sync")
    body =
      branchBar() +
      '<div class="sync-tabs">' +
      ["fetch", "pull", "push", "merge"]
        .map(
          (id) =>
            '<a href="#' +
            id +
            '" class="' +
            (f.id === id ? "chosen" : "") +
            '">' +
            actionLabel(id, byId.get(id).action) +
            "</a>",
        )
        .join("") +
      "</div>";
  if (!primary && !activeCompare) body += tray(f);
  content.innerHTML =
    '<header class="content-head"><h1>' +
    esc(
      home ? "Your projects" : activeCompare ? "Compare branches" : space.title,
    ) +
    '</h1><div class="head-actions">' +
    (activeCompare
      ? '<a href="#pull">' + actionLabel("pull", "Pull") + '</a><a href="#push">' + actionLabel("push", "Push") + '</a>'
      : "") +
    actions(space, f) +
    "</div></header>" +
    body +
    '<div id="result" role="status"></div><details class="terminal-help"><summary>Terminal equivalent</summary><code>' +
    esc(f.command) +
    "</code></details>";
  document.querySelector("#action-picker").onchange = (e) => go(e.target.value);
  document.querySelector("#browse")?.addEventListener("click", openLocal);
  document.querySelector("#project-search")?.addEventListener("input", (e) => {
    const query = e.target.value.trim().toLowerCase(),
      buttons = [...content.querySelectorAll("[data-project]")];
    buttons.forEach((b) => {
      b.hidden = !b.textContent.toLowerCase().includes(query);
    });
    document.querySelector("#empty-projects").hidden = buttons.some(
      (b) => !b.hidden,
    );
  });
  content.querySelectorAll("[data-project]").forEach(
    (b) =>
      (b.onclick = () => {
        current = projects[Number(b.dataset.project)];
        go(current.entry);
      }),
  );
  content
    .querySelectorAll("[data-file]")
    .forEach(
      (b) =>
        (b.onchange = () =>
          b.checked
            ? staged.add(b.dataset.file)
            : staged.delete(b.dataset.file)),
    );
  const result = document.querySelector("#result");
  document.querySelector("#quick-commit")?.addEventListener("click", () => {
    const message = document.querySelector("#message").value.trim();
    if (!message || !staged.size) {
      result.textContent = "Select files and enter a commit message.";
      return;
    }
    history.unshift(message);
    staged.clear();
    route();
    document.querySelector("#result").textContent = "Saved in this preview.";
  });
  document.querySelector("#inline-action")?.addEventListener("submit", (e) => {
    e.preventDefault();
    if (f.id === "sign-out") {
      signOut();
      return;
    }
    if (
      f.id === "artifact-store" &&
      document.querySelector("#choice").selectedIndex === 1
    ) {
      result.textContent = "Insufficient capacity for 348 MiB.";
      return;
    }
    const child = f.next ? byId.get(f.next) : null;
    result.innerHTML =
      '<div class="success"><strong>' +
      esc(f.outcome) +
      "</strong>" +
      (child
        ? '<a href="#' + child.id + '">' + esc(child.title) + " →</a>"
        : "") +
      "</div>";
  });
  const source = document.querySelector("#source");
  if (source) {
    source.value = branch;
    source.onchange = () => {
      branch = source.value;
      route();
    };
  }
  const map = document.querySelector("#branch-map");
  if (map) dispose=BranchMap.mount(map,{source:branch,compare(name){branch=name;go(current.entry || "geometry");}});
  const viewer = document.querySelector("#interactive");
  if (viewer)
    dispose = ReviewCanvas.mount(
      viewer,
      f.id === "geometry" ? "geometry" : "circuit",
      { branches: ["main", branch] },
    );
  const sheet = document.querySelector("#csv-review");
  if (sheet) dispose = mountSheets(sheet, ["main", branch]);
  paintFigures();
}
function route() {
  dispose?.();
  dispose = null;
  const hash = location.hash.slice(1),
    space = spaces.find((s) => s.id === hash);
  let previousCategory = "";
  if (hash.startsWith("library/"))
    try {
      previousCategory = decodeURIComponent(hash.slice(8));
    } catch {}
  const f =
    byId.get(hash) ||
    flows.find((f) => f.group === previousCategory) ||
    byId.get(space?.entry || "open");
  if (!signedIn || f.id === "sign-in") signIn();
  else
    presentation(
      spaces.find((s) => s.actions.includes(f.id)),
      f,
    );
  content.scrollTop = 0;
  document.title = (!signedIn ? "Sign in" : f.title) + " · Trunk";
}
window.addEventListener("hashchange", route);
window.addEventListener("resize", paintFigures);
route();
document.fonts.ready.then(paintFigures);
