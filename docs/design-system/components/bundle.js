/* @ds-bundle: {"format":4,"namespace":"Legos","components":[{"name":"Icon"},{"name":"Button"},{"name":"IconButton"},{"name":"Status"},{"name":"AgentMark"},{"name":"ChatCorner"},{"name":"Field"},{"name":"Segmented"},{"name":"Choice"},{"name":"Combobox"},{"name":"Kbd"},{"name":"TypeTag"},{"name":"Tag"},{"name":"Meter"},{"name":"Checklist"},{"name":"ApprovalCard"},{"name":"GoalCard"},{"name":"Timeline"},{"name":"DiffView"},{"name":"SendButton"},{"name":"QueuedMessage"},{"name":"FileTile"},{"name":"Quote"},{"name":"MessageActions"},{"name":"ComposerMenu"},{"name":"QuickReplies"},{"name":"NewThreadLanding"},{"name":"UpdateCard"},{"name":"TourHint"},{"name":"Stepper"},{"name":"PromptBar"},{"name":"UsageList"},{"name":"StatusBar"},{"name":"AppRow"}]} */
(function () {
  var R = window.React, h = R.createElement;
  function cx() { return Array.prototype.filter.call(arguments, Boolean).join(" "); }

  var P = {
    home: "M3 10.5 12 3l9 7.5V20a1 1 0 0 1-1 1h-5v-6h-6v6H4a1 1 0 0 1-1-1z",
    inbox: "M3 13h5l1.5 3h5L16 13h5M5.5 5h13L21 13v6a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-6z",
    spaces: "M12 3 3 7.5l9 4.5 9-4.5zM3 12l9 4.5 9-4.5M3 16.5 12 21l9-4.5",
    agents: "M9 3h6M12 3v3M6 6h12a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2zM9 11v2M15 11v2M2 12h2M20 12h2",
    settings: "M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z",
    sun: "M12 16a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4",
    moon: "M20 14.5A8 8 0 0 1 9.5 4 8 8 0 1 0 20 14.5z",
    search: "M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14zM20 20l-4-4",
    plus: "M12 5v14M5 12h14",
    userPlus: "M15 20v-1.5a4 4 0 0 0-4-4H6.5a4 4 0 0 0-4 4V20M8.75 11a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7M19 8v6M22 11h-6",
    check: "M5 12.5l4.5 4.5L19 7.5",
    x: "M6 6l12 12M18 6 6 18",
    alert: "M12 9v4M12 17h.01M10.3 3.9 2.4 18a2 2 0 0 0 1.7 3h15.8a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0z",
    play: "M7 4.5v15l12-7.5z",
    pause: "M8 5v14M16 5v14",
    branch: "M6 3v12M18 9a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM6 21a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM18 9a9 9 0 0 1-9 9",
    merge: "M6 21V9a9 9 0 0 0 9 9M18 21a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM6 9a3 3 0 1 0 0-6 3 3 0 0 0 0 6z",
    repo: "M9 20H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.93a2 2 0 0 1 1.66.9l.82 1.2a2 2 0 0 0 1.66.9H20a2 2 0 0 1 2 2v5M11 12a2 2 0 1 0 4 0a2 2 0 1 0-4 0M18 19c-2.8 0-5-2.2-5-5v8M18 19a2 2 0 1 0 4 0a2 2 0 1 0-4 0",
    chat: "M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z",
    folder: "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z",
    file: "M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8zM14 3v5h5",
    terminal: "M4 17l6-5-6-5M12 19h8",
    apple: "M12 20.94c1.5 0 2.75 1.06 4 1.06 3 0 6-8 6-12.22A4.91 4.91 0 0 0 17 5c-2.22 0-4 1.44-5 2-1-.56-2.78-2-5-2a4.9 4.9 0 0 0-5 4.78C2 14 5 22 8 22c1.25 0 2.5-1.06 4-1.06zM10 2c1 .5 2 2 2 5",
    compass: "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM15.5 8.5l-2 5-5 2 2-5z",
    shield: "M12 21s8-3.5 8-10V5l-8-3-8 3v6c0 6.5 8 10 8 10zM9 12l2 2 4-4",
    feather: "M20 4c-6 0-12 4-13 13l-3 3M16 8 4 20M7 17h7c3 0 6-3 6-7",
    hammer: "M14 12 5 21l-2-2 9-9M13 4l7 7-3 3-7-7zM13 4l2-2 3 3",
    pencil: "M12 20h9M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4z",
    fork: "M16 3h5v5M21 3l-7.6 7.6A4.7 4.7 0 0 1 10 12H3M16 21h5v-5M21 21l-6-6",
    steer: "M15 10l5 5-5 5M4 4v7a4 4 0 0 0 4 4h12",
    arrowUp: "M12 19V5M6 11l6-6 6 6",
    arrowRight: "M5 12h14M13 6l6 6-6 6",
    arrowLeft: "M19 12H5M11 6l-6 6 6 6",
    chevronRight: "M9 6l6 6-6 6",
    chevronDown: "M6 9l6 6 6-6",
    clock: "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 7v5l3 2",
    coins: "M9 14a6 6 0 1 0 0-12 6 6 0 0 0 0 12zM15.5 9.2A6 6 0 1 1 10 21a6 6 0 0 1-3.2-1",
    brain: "M9 4a3 3 0 0 0-3 3 3 3 0 0 0-2 5 3 3 0 0 0 2 5 3 3 0 0 0 6 1V5a3 3 0 0 0-3-1zM15 4a3 3 0 0 1 3 3 3 3 0 0 1 2 5 3 3 0 0 1-2 5 3 3 0 0 1-6 1",
    link: "M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1",
    server: "M4 4h16v6H4zM4 14h16v6H4zM8 7h.01M8 17h.01",
    plug: "M9 2v5M15 2v5M6 7h12v4a6 6 0 0 1-12 0zM12 17v5",
    fileText: "M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7zM14 2v4a2 2 0 0 0 2 2h4M10 9H8M16 13H8M16 17H8",
    quote: "M16 3a2 2 0 0 0-2 2v6a2 2 0 0 0 2 2 1 1 0 0 1 1 1v1a2 2 0 0 1-2 2 1 1 0 0 0-1 1v2a1 1 0 0 0 1 1 6 6 0 0 0 6-6V5a2 2 0 0 0-2-2zM5 3a2 2 0 0 0-2 2v6a2 2 0 0 0 2 2 1 1 0 0 1 1 1v1a2 2 0 0 1-2 2 1 1 0 0 0-1 1v2a1 1 0 0 0 1 1 6 6 0 0 0 6-6V5a2 2 0 0 0-2-2z",
    image: "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM9 11a2 2 0 1 0 0-4 2 2 0 0 0 0 4zM21 15l-3.086-3.086a2 2 0 0 0-2.828 0L6 21",
    paperclip: "M20 11.5 12 19.5a5 5 0 0 1-7-7l8-8a3.3 3.3 0 0 1 4.7 4.7l-8 8a1.7 1.7 0 0 1-2.4-2.4L14.5 7.5",
    eye: "M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12zM12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6z",
    more: "M5 12h.01M12 12h.01M19 12h.01",
    command: "M9 6a3 3 0 1 0-3 3h12a3 3 0 1 0-3-3v12a3 3 0 1 0 3-3H6a3 3 0 1 0 3 3z",
    target: "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 16a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM12 12h.01",
    flag: "M5 21V4M5 4h11l-2 4 2 4H5",
    refresh: "M20 11a8 8 0 0 0-14.9-3M4 4v4h4M4 13a8 8 0 0 0 14.9 3M20 20v-4h-4",
    lock: "M6 11h12v10H6zM8 11V7a4 4 0 1 1 8 0v4",
    user: "M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM4 21a8 8 0 0 1 16 0",
    sidebar: "M4 4h16v16H4zM9 4v16",
    panelRight: "M4 4h16v16H4zM15 4v16",
    sparkle: "M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8zM19 16l.8 2.2L22 19l-2.2.8L19 22l-.8-2.2L16 19l2.2-.8z",
    book: "M4 5a2 2 0 0 1 2-2h14v16H6a2 2 0 0 0-2 2zM4 19a2 2 0 0 1 2-2h14",
    globe: "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM3 12h18M12 3c2.5 2.5 3.5 5.5 3.5 9s-1 6.5-3.5 9c-2.5-2.5-3.5-5.5-3.5-9S9.5 5.5 12 3z",
    wifi: "M5 12.5a10 10 0 0 1 14 0M8.5 16a5 5 0 0 1 7 0M2 9a15 15 0 0 1 20 0M12 19.5h.01",
    copy: "M9 9h11v11H9zM5 15H4V4h11v1",
    board: "M4 4h4.5v16H4zM10 4h4.5v10H10zM16 4h4v13h-4z",
    table: "M4 5h16v14H4zM4 10h16M4 15h16M10 5v14",
    scale: "M12 3v18M7 21h10M5 7h14M5 7l-3 7c0 1.7 1.3 3 3 3s3-1.3 3-3zM19 7l-3 7c0 1.7 1.3 3 3 3s3-1.3 3-3z",
    zap: "M13 2 4 14h7l-1 8 9-12h-7z",
    pr: "M6 9a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM6 9v12M18 21a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM18 15V9a3 3 0 0 0-3-3h-4M13 3l-2 3 2 3",
    send: "M22 2 11 13M22 2l-7 20-4-9-9-4z"
  };

  function Icon(p) {
    var size = p.size || 16;
    if (p.name === "spinner") {
      return h("svg", { className: cx("lx-icon lx-spin", p.className), width: size, height: size, viewBox: "0 0 24 24", fill: "none", "aria-hidden": p.label ? undefined : true, "aria-label": p.label, role: p.label ? "img" : undefined },
        h("circle", { cx: 12, cy: 12, r: 9, stroke: "currentColor", strokeOpacity: 0.25, strokeWidth: 2.5 }),
        h("path", { d: "M21 12a9 9 0 0 0-9-9", stroke: "currentColor", strokeWidth: 2.5, strokeLinecap: "round" }));
    }
    if (p.name === "dot") {
      return h("svg", { className: cx("lx-icon", p.className), width: size, height: size, viewBox: "0 0 24 24", "aria-hidden": true }, h("circle", { cx: 12, cy: 12, r: 5, fill: "currentColor" }));
    }
    return h("svg", { className: cx("lx-icon", p.className), width: size, height: size, viewBox: "0 0 24 24", fill: "none", stroke: "currentColor", strokeWidth: p.stroke || 1.8, strokeLinecap: "round", strokeLinejoin: "round", "aria-hidden": p.label ? undefined : true, "aria-label": p.label, role: p.label ? "img" : undefined },
      h("path", { d: P[p.name] || P.more }));
  }
  Icon.names = Object.keys(P).concat(["spinner", "dot"]);

  function Button(p) {
    var v = p.variant || "quiet", s = p.size || "md", px = s === "sm" ? 13 : 15, morph = p.busy != null;
    return h("button", { type: p.type || "button", className: cx("lx-btn", "lx-btn-" + v, s !== "md" && "lx-btn-" + s, morph && "lx-btn-morph", p.className), onClick: p.busy ? undefined : p.onClick, disabled: p.disabled, title: p.title, style: p.style, "aria-busy": morph ? !!p.busy : undefined, "aria-disabled": p.busy ? true : undefined },
      morph ? h("span", { className: "lx-btn-icon" }, p.icon && h(Icon, { name: p.icon, size: px }), h(Icon, { name: "spinner", size: px })) : p.icon && h(Icon, { name: p.icon, size: px }),
      morph ? h("span", { className: "lx-btn-label" }, h("span", null, p.children)) : p.children,
      p.trailing && h(Icon, { name: p.trailing, size: px }));
  }

  function IconButton(p) {
    return h("button", { type: "button", className: cx("lx-ibtn", p.size === "md" && "lx-ibtn-md", p.dot && "lx-ibtn-dot", p.className), "aria-label": p.label, title: p.label, "aria-pressed": p.pressed == null ? undefined : !!p.pressed, "aria-expanded": p.expanded, disabled: p.disabled, onClick: p.onClick, style: p.style },
      h(Icon, { name: p.icon, size: p.size === "md" ? 17 : 15 }),
      p.reveal && h("span", { className: "lx-ibtn-words", "aria-hidden": true }, h("span", null, h("span", null, p.reveal === true ? p.label : p.reveal))));
  }

  function Switch(p) {
    return h("button", { type: "button", role: "switch", className: cx("lx-switch", p.className), "aria-checked": !!p.checked, "aria-label": p.label, disabled: p.disabled, onClick: function () { p.onChange && p.onChange(!p.checked); } }, h("span", null));
  }

  function Select(p) {
    var st = R.useState(false), open = st[0], setOpen = st[1], root = R.useRef(null), trigger = R.useRef(null);
    function items() { return Array.prototype.slice.call(root.current ? root.current.querySelectorAll('[role="menuitemradio"]:not(:disabled)') : []); }
    function close() { setOpen(false); if (trigger.current) trigger.current.focus(); }
    R.useEffect(function () {
      if (!open) return;
      var list = items(), on = list.filter(function (i) { return i.getAttribute("aria-checked") === "true"; })[0] || list[0];
      if (on) on.focus();
      function away(e) { if (root.current && !root.current.contains(e.target)) setOpen(false); }
      document.addEventListener("mousedown", away);
      return function () { document.removeEventListener("mousedown", away); };
    }, [open]);
    var current = p.options.filter(function (o) { return o.id === p.value; })[0];
    return h("div", { ref: root, className: cx("lx-select", p.className),
      onBlur: function (e) { if (e.relatedTarget && !e.currentTarget.contains(e.relatedTarget)) setOpen(false); },
      onKeyDown: function (e) {
        if (!open) return;
        if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); close(); return; }
        var list = items(), at = list.indexOf(document.activeElement);
        var next = e.key === "ArrowDown" ? (at + 1) % list.length : e.key === "ArrowUp" ? (at - 1 + list.length) % list.length : e.key === "Home" ? 0 : e.key === "End" ? list.length - 1 : -1;
        if (next < 0) return;
        e.preventDefault(); list[next].focus();
      } },
      h("button", { ref: trigger, type: "button", className: "lx-select-trigger", disabled: p.disabled, "aria-label": p.label + " · " + (current ? current.label : p.placeholder || "None"), "aria-haspopup": "menu", "aria-expanded": open, onClick: function () { setOpen(!open); } },
        h("span", null, current ? current.label : p.placeholder), h(Icon, { name: "chevronDown", size: 14 })),
      open && h("div", { role: "menu", "aria-label": p.label, className: cx("lx-menu", "lx-menu-down", "lx-select-menu", p.align !== "left" && "lx-menu-right") }, p.options.map(function (o) {
        return h("button", { key: o.id, type: "button", role: "menuitemradio", tabIndex: -1, "aria-checked": o.id === p.value, disabled: o.disabled, className: "lx-menu-item", onClick: function () { close(); if (o.id !== p.value) p.onChange(o.id); } },
          h("span", { className: "lx-menu-main" }, h("span", { className: "lx-menu-name" }, o.label), o.note && h("span", { className: "lx-menu-note" }, o.note)),
          o.id === p.value && h(Icon, { name: "check", size: 14, className: "lx-menu-check" }));
      })));
  }

  var STATUS = {
    working: { icon: "spinner", word: "Working" },
    needs: { icon: "alert", word: "Needs you" },
    done: { icon: "check", word: "Done" },
    failed: { icon: "x", word: "Failed" },
    queued: { icon: "clock", word: "Queued" }
  };
  function Status(p) {
    var s = STATUS[p.state] || STATUS.queued;
    return h("span", { className: cx("lx-status", "lx-status-" + (p.state || "queued"), p.className), title: p.compact ? (p.children || s.word) : undefined },
      h(Icon, { name: s.icon, size: 13, stroke: 2.2, label: p.compact ? (p.children || s.word) : undefined }), !p.compact && (p.children || s.word));
  }

  function AgentCharacter(p) {
    return h("picture", { className: "lx-char-wrap" },
      p.anim && !p.still && h("source", { srcSet: p.anim, media: "(prefers-reduced-motion: no-preference)" }),
      h("img", { src: p.src, alt: p.alt || "", draggable: false, className: p.className || cx("lx-char", "lx-char-" + (p.size || "md")) }));
  }

  var ROLES = { planner: "compass", builder: "terminal", reviewer: "shield", writer: "feather", researcher: "globe" };
  function AgentMark(p) {
    var glyph = p.character
      ? h(AgentCharacter, { src: p.character.src, anim: p.character.anim, still: p.size !== "lg", className: "lx-agent-glyph lx-agent-char" })
      : h("span", { className: "lx-agent-glyph" }, h(Icon, { name: ROLES[p.role] || "agents", size: p.size === "sm" ? 11 : p.size === "lg" ? 17 : 13, stroke: 2 }));
    return h("span", { className: cx("lx-agent", p.size && "lx-agent-" + p.size, p.active && "lx-agent-active", p.className), title: p.name + (p.engine ? " · " + p.engine : "") + (p.working ? " · working" : "") },
      p.working ? h("span", { className: "lx-agent-working" }, glyph) : glyph,
      !p.iconOnly && h("span", { style: { display: "flex", flexDirection: "column", minWidth: 0 } },
        h("span", { className: "lx-agent-name" }, p.name),
        p.engine && p.size === "lg" && h("span", { className: "lx-agent-meta" }, p.engine)));
  }

  function ChatCorner(p) {
    return h("div", { className: cx("lx-chat-corner", p.className), style: p.style },
      h("span", { className: "lx-row", style: { gap: 8 }, "aria-label": "Agents in this chat" },
        (p.agents || []).map(function (a) { return h(AgentMark, Object.assign({ key: a.name, size: "sm", iconOnly: true }, a)); })),
      p.extra,
      p.onSettings !== null && h(IconButton, { icon: "settings", label: "Conversation settings", onClick: p.onSettings }));
  }

  function Field(p) {
    var id = p.id || ("f-" + String(p.label || "").replace(/\W+/g, "-").toLowerCase());
    return h("label", { className: cx("lx-field", p.error && "lx-field-error", p.className), htmlFor: id, style: p.style },
      p.label && h("span", { className: "lx-field-label" }, p.label),
      h("span", { className: cx("lx-input", p.mono && "lx-input-mono") },
        p.icon && h(Icon, { name: p.icon, size: 14 }),
        h("input", { id: id, value: p.value, defaultValue: p.defaultValue, placeholder: p.placeholder, onChange: p.onChange, autoFocus: p.autoFocus, maxLength: p.maxLength, inputMode: p.inputMode, "aria-invalid": p.error ? true : undefined }),
        p.trailing),
      (p.error || p.hint) && h("span", { className: "lx-field-hint" }, p.error || p.hint));
  }

  function Segmented(p) {
    return h("div", { className: cx("lx-seg", p.className), role: "group", "aria-label": p.label },
      p.options.map(function (o) {
        var val = o.value || o, lab = o.label || o;
        return h("button", { key: val, type: "button", "aria-pressed": p.value === val, onClick: function () { p.onChange && p.onChange(val); } }, o.icon && h(Icon, { name: o.icon, size: 13 }), lab);
      }));
  }

  function Choice(p) {
    var name = R.useId();
    return h("div", { className: cx("lx-choice", "lx-choice-" + (p.look || "cards"), p.className), role: "radiogroup", "aria-label": p.label },
      p.options.map(function (o) {
        return h("label", { key: o.id, className: "lx-choice-item", title: o.title },
          h("input", { type: "radio", name: name, value: o.id, checked: o.id === p.value, disabled: p.disabled || o.disabled, onChange: function () { p.onChange(o.id); } }),
          (o.media || o.icon) && h("span", { className: "lx-choice-media", "aria-hidden": true }, o.media || h(Icon, { name: o.icon, size: p.look === "pills" ? 14 : 16 })),
          h("span", { className: "lx-choice-main" }, h("span", { className: "lx-choice-name" }, o.label), o.note && h("span", { className: "lx-choice-note" }, o.note)));
      }), p.more && h("button", { type: "button", className: cx("lx-choice-item", "lx-choice-more", p.more.on && "lx-choice-on"), "aria-expanded": p.more.expanded, "aria-label": p.more.title, title: p.more.title, onClick: p.more.onClick },
        h("span", { className: "lx-choice-media", "aria-hidden": true }, p.more.media || h(Icon, { name: "search", size: 16 })),
        h("span", { className: "lx-choice-main" }, h("span", { className: "lx-choice-name" }, p.more.label), p.more.note && h("span", { className: "lx-choice-note" }, p.more.note))));
  }

  function Combobox(p) {
    var st = R.useState(false), open = st[0], setOpen = st[1], root = R.useRef(null), field = R.useRef(null);
    var qs = R.useState(""), query = qs[0], setQuery = qs[1];
    var ac = R.useState(0), active = ac[0], setActive = ac[1];
    var dr = R.useState(false), up = dr[0], setUp = dr[1];
    var listId = R.useId(), words = query.trim().toLowerCase();
    var current = p.options.filter(function (o) { return o.id === p.value; })[0];
    var shown = p.options.filter(function (o) { return [o.label, o.note, o.group].join(" ").toLowerCase().indexOf(words) >= 0; });
    var at = Math.min(active, shown.length - 1);
    function show() {
      if (open || p.disabled) return;
      var box = root.current.getBoundingClientRect();
      setUp(window.innerHeight - box.bottom < 280 && box.top > 280);
      setQuery(""); setActive(Math.max(0, p.options.indexOf(current))); setOpen(true);
    }
    function pick(o) { if (!o || o.disabled) return; setOpen(false); if (o.id !== p.value) p.onChange(o.id); }
    R.useEffect(function () {
      var el = open && document.getElementById(listId + at);
      if (el) el.scrollIntoView({ block: "nearest" });
    }, [open, at]);
    return h("div", { ref: root, className: cx("lx-combo", p.quiet && "lx-combo-quiet", p.className), onBlur: function (e) { if (!e.currentTarget.contains(e.relatedTarget)) setOpen(false); } },
      h("label", { className: "lx-combo-field", onMouseDown: function (e) { if (open && e.target !== field.current) { e.preventDefault(); setOpen(false); } } },
        !open && current && (current.media || current.icon) && h("span", { className: cx("lx-combo-media", current.media && "lx-combo-face"), "aria-hidden": true }, current.media || h(Icon, { name: current.icon, size: 14 })),
        h("input", { ref: field, role: "combobox", type: "text", autoComplete: "off", spellCheck: false, "aria-label": p.label, "aria-expanded": open, "aria-autocomplete": "list", "aria-controls": listId, "aria-activedescendant": open && shown.length ? listId + at : undefined,
          disabled: p.disabled, value: open ? query : current ? current.text || current.label : "", placeholder: open && current ? current.text || current.label : p.placeholder,
          onClick: show, onChange: function (e) { if (!open) show(); setQuery(e.target.value); setActive(0); },
          onKeyDown: function (e) {
            if (e.key === "ArrowDown" || e.key === "ArrowUp") {
              e.preventDefault();
              if (!open) show(); else if (shown.length) setActive((at + (e.key === "ArrowDown" ? 1 : shown.length - 1)) % shown.length);
            } else if (e.key === "Enter" && open && !e.nativeEvent.isComposing) { e.preventDefault(); pick(shown[at]); }
            else if (e.key === "Escape" && open) { e.preventDefault(); e.stopPropagation(); setOpen(false); }
          } })),
      open && h("div", { id: listId, role: "listbox", "aria-label": p.label, className: cx("lx-menu", "lx-menu-list", "lx-combo-list", !up && "lx-menu-down") },
        shown.map(function (o, i) {
          return h(R.Fragment, { key: o.id },
            o.group && (!i || shown[i - 1].group !== o.group) && h("div", { className: "lx-menu-head", role: "presentation" }, o.group),
            h("div", { id: listId + i, role: "option", "aria-selected": o.id === p.value, "aria-disabled": o.disabled || undefined, "data-active": i === at || undefined, className: "lx-menu-item",
              onMouseDown: function (e) { e.preventDefault(); }, onMouseMove: function () { setActive(i); }, onClick: function () { pick(o); } },
              (o.media || o.icon) && h("span", { className: cx("lx-combo-media", o.media && "lx-combo-face"), "aria-hidden": true }, o.media || h(Icon, { name: o.icon, size: 14 })),
              h("span", { className: "lx-menu-main" }, h("span", { className: "lx-menu-name" }, o.label), o.note && h("span", { className: "lx-menu-note" }, o.note)),
              o.id === p.value && h(Icon, { name: "check", size: 14, className: "lx-menu-check" })));
        }),
        !shown.length && h("p", { className: "lx-menu-empty" }, p.empty || "Nothing matches")));
  }

  function Tag(p) { return h("span", { className: cx("lx-tag", p.className) }, p.children); }

  function Kbd(p) { return h("kbd", { className: "lx-kbd" }, p.children); }

  function Meter(p) {
    var pct = Math.max(0, Math.min(100, (p.value / (p.max || 1)) * 100));
    return h("div", { className: cx("lx-meter", pct >= (p.warnAt || 80) && "lx-meter-warn", p.className) },
      (p.label || p.detail) && h("div", { className: "lx-meter-head" }, h("span", null, p.label), h("span", { className: "lx-mono" }, p.detail)),
      h("div", { className: "lx-meter-track", role: "progressbar", "aria-valuenow": Math.round(pct), "aria-valuemin": 0, "aria-valuemax": 100, "aria-label": p.label }, h("div", { className: "lx-meter-fill", style: { width: pct + "%" } })));
  }

  function Checklist(p) {
    return h("ul", { className: "lx-checks" }, p.items.map(function (c, i) {
      var st = c.state || "pending";
      var ic = st === "met" ? h(Icon, { name: "check", size: 11, stroke: 3 }) : st === "failed" ? h(Icon, { name: "x", size: 11, stroke: 3 }) : st === "running" ? h(Icon, { name: "spinner", size: 11 }) : null;
      return h("li", { key: i, className: cx("lx-check", "lx-check-" + st) },
        h("span", { className: "lx-check-box", "aria-label": st }, ic),
        h("span", { className: "lx-check-text" }, c.text),
        c.by && h("span", { className: "lx-check-by" }, c.by));
    }));
  }

  function GoalCard(p) {
    var state = p.state || (p.needs && "needs");
    return h("div", { className: "lx-card" },
      h("div", { className: "lx-card-head" },
        h(Icon, { name: "target", size: 15, className: "lx-muted" }),
        h("span", { className: "lx-card-title" }, p.title),
        state && h(Status, { state: state }, p.stateLabel)),
      h("div", { className: "lx-card-body" },
        p.summary && h("div", { style: { fontSize: 12.5, lineHeight: "18px", color: "var(--ink-2)" } }, p.summary),
        h("div", { className: "lx-field-label" }, "Done when"),
        h(Checklist, { items: p.checks || [] }),
        p.jobs && h(R.Fragment, null,
          h("div", { className: "lx-field-label", style: { marginTop: 2 } }, "Jobs"),
          p.jobs.map(function (j, i) {
            return h("div", { key: i, style: { display: "flex", alignItems: "center", gap: 8, fontSize: 12.5 } },
              h(AgentMark, { name: j.agent, role: j.role, size: "sm" }),
              h("span", { style: { flex: 1, minWidth: 0, color: "var(--ink-2)", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" } }, j.task),
              h("span", { className: "lx-mono lx-muted", style: { fontSize: 11 } }, j.branch));
          })),
        p.budget && h(Meter, { label: "Budget", value: p.budget.used, max: p.budget.max, detail: "$" + p.budget.used.toFixed(2) + " / $" + p.budget.max.toFixed(2) })),
      p.actions && h("div", { className: "lx-card-foot" }, p.actions));
  }

  function DiffView(p) {
    var add = 0, del = 0;
    p.lines.forEach(function (l) { if (l.t === "+") add++; if (l.t === "-") del++; });
    return h("div", { className: "lx-diff" },
      h("div", { className: "lx-diff-head" }, h(Icon, { name: "file", size: 13 }), h("span", { style: { flex: 1 } }, p.path), h("span", { className: "lx-add" }, "+" + add), h("span", { className: "lx-del" }, "−" + del)),
      p.lines.map(function (l, i) {
        return h(R.Fragment, { key: i },
          h("div", { className: cx("lx-diff-line", l.t === "+" && "lx-diff-add", l.t === "-" && "lx-diff-del") },
            h("span", { className: "lx-diff-n" }, l.n || ""), h("span", { className: "lx-diff-s" }, l.t === "+" ? "+" : l.t === "-" ? "−" : " "),
            h("span", { dangerouslySetInnerHTML: { __html: l.html || esc(l.code || "") } })),
          l.note && h("div", { className: "lx-diff-note" }, h(AgentMark, { name: l.note.agent, role: l.note.role || "reviewer", size: "sm", iconOnly: true }), h("span", null, l.note.text)));
      }));
  }
  function esc(s) { return String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;"); }

  function UpdateCard(p) {
    var phase = p.phase || "available", busy = phase === "installing" || phase === "restarting";
    var title = phase === "failed" ? "Couldn't update to " + p.latest : phase === "waiting" ? "Legos Studio " + p.latest + " is ready" : busy ? "Updating to " + p.latest : "Legos Studio " + p.latest + " is available";
    var body = phase === "installing"
      ? h("div", { className: "lx-update-progress" }, h("span", null, "Downloading " + p.latest + "… " + (p.progress || 0) + "%"), h("span", { className: "lx-update-bar" }, h("span", { style: { width: (p.progress || 0) + "%" } })))
      : phase === "restarting" ? h("span", null, "Restarting Legos Studio…")
      : phase === "waiting" ? h("span", null, "It starts when the running work is finished.")
      : phase === "failed" ? h("span", null, "The download stopped. Check your connection, then try again.")
      : h("span", null, "Updating restarts the app and its server. If agents are working, you choose first.");
    return h("aside", { className: cx("lx-update", p.floating && "lx-update-floating", p.className), role: "status", "aria-label": "App update", style: p.style },
      h(Icon, { name: phase === "failed" ? "alert" : "arrowUp", size: 16, className: phase === "failed" ? "lx-update-icon-failed" : "lx-update-icon" }),
      h("div", { className: "lx-update-main" },
        h("div", { className: "lx-update-title" }, title),
        h("div", { className: "lx-update-body" }, body),
        !busy && h("div", null, h(Button, { variant: phase === "waiting" ? "danger" : "accent", size: "sm", icon: phase === "failed" ? "refresh" : undefined, onClick: p.onUpdate }, phase === "failed" ? "Retry" : phase === "waiting" ? "Stop work and update" : "Update and restart"))),
      !busy && p.onSkip && h(IconButton, { icon: "x", label: phase === "waiting" ? "Cancel update" : "Skip " + p.latest, onClick: p.onSkip }));
  }

  function QuickReplies(p) {
    if (!p.options || !p.options.length) return null;
    return h("div", { className: cx("lx-replies", p.className), "aria-label": "Suggested replies", style: p.style },
      p.options.map(function (o) { return h("button", { key: o.label, type: "button", className: "lx-reply", onClick: o.onClick }, o.label); }));
  }

  function TourHint(p) {
    return h("div", { className: cx("lx-tour", p.className), role: "dialog", "aria-label": p.title, style: p.style },
      h("div", { className: "lx-tour-title" }, p.title),
      h("p", { className: "lx-tour-body" }, p.body),
      h("div", { className: "lx-tour-foot" },
        h("span", { className: "lx-tour-step lx-mono" }, p.step + " of " + p.total),
        h("button", { type: "button", className: "lx-tour-skip", onClick: p.onSkip }, "Skip"),
        h("button", { type: "button", className: "lx-tour-next", onClick: p.onNext }, p.step === p.total ? "Done" : "Next")));
  }

  function ComposerChip(p) {
    return h("button", { type: "button", className: "lx-chip", onClick: p.onClick, title: p.title, disabled: p.disabled, "aria-label": p.ariaLabel, "aria-expanded": p.expanded, "aria-haspopup": p.menu ? "menu" : undefined },
      p.icon && h(Icon, { name: p.icon, size: 15 }),
      h("span", { className: "lx-chip-label" }, p.label),
      p.detail && h("span", { className: "lx-chip-detail" }, p.detail),
      p.menu && h(Icon, { name: "chevronDown", size: 13 }));
  }

  /* Room for a menu beside its trigger, inside every parent that would cut it off. */
  function menuRoom(root) {
    var box = root.getBoundingClientRect(), top = 0, bottom = window.innerHeight;
    for (var el = root.parentElement; el; el = el.parentElement) {
      if (getComputedStyle(el).overflowY === "visible") continue;
      var r = el.getBoundingClientRect(); top = Math.max(top, r.top); bottom = Math.min(bottom, r.bottom);
    }
    var above = box.top - top, below = bottom - box.bottom, down = above < 320 && below > above;
    return { down: down, height: Math.min(320, (down ? below : above) - 16) };
  }

  function ComposerMenu(p) {
    var st = R.useState(false), open = st[0], setOpen = st[1], ref = R.useRef(null);
    var rs = R.useState(null), room = rs[0], setRoom = rs[1];
    R.useLayoutEffect(function () { if (open) setRoom(menuRoom(ref.current)); }, [open]);
    R.useEffect(function () {
      if (!open) return;
      function away(e) { if (ref.current && !ref.current.contains(e.target)) setOpen(false); }
      function key(e) { if (e.key === "Escape") setOpen(false); }
      document.addEventListener("mousedown", away); document.addEventListener("keydown", key);
      return function () { document.removeEventListener("mousedown", away); document.removeEventListener("keydown", key); };
    }, [open]);
    R.useEffect(function () {
      var on = open && ref.current.querySelector('[aria-checked="true"]');
      if (on) on.scrollIntoView({ block: "nearest" });
    }, [open, room]);
    return h("div", { ref: ref, className: "lx-menu-root" },
      h(ComposerChip, { icon: p.icon, label: p.label, detail: p.detail, menu: true, disabled: p.disabled, ariaLabel: p.title, expanded: open, onClick: function () { setOpen(!open); } }),
      open && h("div", { role: "menu", "aria-label": p.title, className: cx("lx-menu", "lx-menu-scroll", room && room.down && "lx-menu-down", p.align === "right" && "lx-menu-right"), style: room ? { maxHeight: room.height } : undefined }, p.options.map(function (o) {
        return h("button", { key: o.id, type: "button", role: "menuitemradio", "aria-checked": p.value === o.id, disabled: o.disabled, className: "lx-menu-item", onClick: function () { p.onChange(o.id); setOpen(false); } },
          h("span", { className: "lx-menu-main" }, h("span", null, o.label), o.note && h("span", { className: "lx-menu-note" }, o.note)),
          p.value === o.id && h(Icon, { name: "check", size: 14, className: "lx-menu-check" }));
      })));
  }

  function AgentPicker(p) {
    var st = R.useState(false), open = st[0], setOpen = st[1], ref = R.useRef(null);
    var qs = R.useState(""), query = qs[0], setQuery = qs[1];
    var ac = R.useState(0), active = ac[0], setActive = ac[1];
    var dr = R.useState(false), down = dr[0], setDown = dr[1];
    var listId = R.useId();
    function close() { setOpen(false); setTimeout(function () { var chip = ref.current && ref.current.querySelector("button"); if (chip) chip.focus(); }); }
    R.useEffect(function () {
      if (!open) return;
      function away(e) { if (ref.current && !ref.current.contains(e.target)) setOpen(false); }
      document.addEventListener("mousedown", away);
      return function () { document.removeEventListener("mousedown", away); };
    }, [open]);
    var current = p.agents.filter(function (a) { return a.id === p.value; })[0];
    var found = p.agents.filter(function (a) { return a.name.toLowerCase().indexOf(query.trim().toLowerCase()) >= 0; });
    var inside = found.filter(function (a) { return !a.outside; }), outside = found.filter(function (a) { return a.outside; });
    var shown = inside.concat(outside), at = Math.min(active, shown.length - 1);
    function pick(a) { close(); if (a.id !== p.value) p.onChange(a.id); }
    function move(e) {
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        if (shown.length) setActive((at + (e.key === "ArrowDown" ? 1 : shown.length - 1)) % shown.length);
      } else if (e.key === "Enter" && !e.nativeEvent.isComposing) {
        e.preventDefault();
        if (shown[at] && !p.disabled) pick(shown[at]);
      } else if (e.key === "Escape") close();
    }
    R.useEffect(function () {
      var el = open && document.getElementById(listId + at);
      if (el) el.scrollIntoView({ block: "nearest" });
    }, [open, at]);
    function row(a) {
      var i = shown.indexOf(a);
      return h("div", { key: a.id, id: listId + i, role: "option", "aria-selected": p.value === a.id, "aria-disabled": p.disabled || undefined, "data-active": i === at || undefined, className: "lx-menu-item",
        onMouseDown: function (e) { e.preventDefault(); }, onMouseMove: function () { setActive(i); }, onClick: function () { if (!p.disabled) pick(a); } },
        a.avatar,
        h("span", { className: "lx-menu-main" }, h("span", { className: "lx-menu-name" }, a.name)),
        p.value === a.id && h(Icon, { name: "check", size: 14, className: "lx-menu-check" }));
    }
    function toggle() {
      if (open) return setOpen(false);
      var ordered = p.agents.filter(function (a) { return !a.outside; }).concat(p.agents.filter(function (a) { return a.outside; }));
      setQuery(""); setActive(Math.max(0, ordered.indexOf(current)));
      setDown(window.innerHeight - ref.current.getBoundingClientRect().bottom > 320);
      setOpen(true);
    }
    var label = current ? h("span", { className: "lx-agent-label" }, current.avatar, h("span", { className: "lx-menu-name" }, current.name)) : "Pick an agent";
    return h("div", { ref: ref, className: "lx-menu-root", onBlur: function (e) { if (!e.currentTarget.contains(e.relatedTarget)) setOpen(false); } },
      h(ComposerChip, { label: label, ariaLabel: "Agent", expanded: open, onClick: toggle }),
      open && h("div", { className: cx("lx-menu", "lx-menu-agent", down && "lx-menu-down") },
        h("label", { className: "lx-menu-search" },
          h("input", { role: "combobox", "aria-label": "Search agents", "aria-expanded": true, "aria-controls": listId, "aria-activedescendant": shown.length ? listId + at : undefined,
            autoFocus: true, value: query, placeholder: "Change agent…", onChange: function (e) { setQuery(e.target.value); setActive(0); }, onKeyDown: move })),
        h("div", { id: listId, role: "listbox", "aria-label": "Agents", className: "lx-menu-list" },
          p.spaceName && !query && h("div", { className: "lx-menu-head" }, "In this space"),
          inside.map(row),
          p.spaceName && !query && !inside.length && h("p", { className: "lx-menu-empty" }, "No agents yet"),
          outside.length > 0 && h("div", { className: "lx-menu-head lx-menu-split" }, "Add to " + p.spaceName),
          outside.map(row),
          query && !shown.length && h("p", { className: "lx-menu-empty" }, "No agent matches"))));
  }

  /* Effort: one quiet word that opens sideways into the levels, and closes again on a pick. */
  var EFFORTS = ["low", "medium", "high", "max", "ultra"];
  function EffortPicker(p) {
    var st = R.useState(false), open = st[0], setOpen = st[1], ref = R.useRef(null);
    var options = p.options && EFFORTS.map(function (id) { return p.options.filter(function (o) { return o.id.toLowerCase() === id; })[0]; }).filter(Boolean);
    var current = p.options && p.options.filter(function (o) { return o.id === p.value; })[0];
    function title(o) { var s = o.name || o.id; return s.charAt(0).toUpperCase() + s.slice(1); }
    var label = current ? title(current) : p.value && !p.options ? title({ id: p.value }) : "Effort";
    R.useEffect(function () {
      if (!open) return;
      function away(e) { if (ref.current && !ref.current.contains(e.target)) setOpen(false); }
      document.addEventListener("mousedown", away);
      return function () { document.removeEventListener("mousedown", away); };
    }, [open]);
    /* The chip is replaced on open: hold focus on the group until a level can take it. */
    R.useEffect(function () {
      if (open && !ref.current.contains(document.activeElement)) ref.current.querySelector(".lx-effort-options").focus();
    }, [open]);
    function close() { setOpen(false); setTimeout(function () { var chip = ref.current && ref.current.querySelector("button"); if (chip) chip.focus(); }); }
    return h("div", { ref: ref, className: "lx-effort", onKeyDown: function (e) { if (open && e.key === "Escape") close(); },
      onBlur: function (e) { if (e.relatedTarget && !e.currentTarget.contains(e.relatedTarget)) setOpen(false); } },
      !open
        ? h(ComposerChip, { label: label, ariaLabel: "Effort", expanded: false, disabled: p.disabled, onClick: function () { if (p.onOpen) p.onOpen(); setOpen(true); } })
        : h("div", { className: "lx-effort-options", role: "group", "aria-label": "Effort", tabIndex: -1 },
          options && options.length
            ? options.map(function (o) {
              return h("button", { key: o.id, type: "button", "aria-pressed": o.id === p.value, disabled: p.disabled, autoFocus: o.id === p.value,
                onClick: function () { close(); if (o.id !== p.value) p.onChange(o.id); } }, title(o));
            })
            : h("span", { role: "status" }, p.note || (options ? "No effort levels" : "Loading…"))));
  }

  /* Where the work runs: text, not a control. */
  function WorkContext(p) {
    return h("span", { className: "lx-work-context", title: p.title },
      p.icon && h(Icon, { name: p.icon, size: 14 }), h("span", null, p.children));
  }

  function SendButton(p) {
    var stop = !!p.onStop, label = stop ? "Stop turn" : p.label || "Send";
    return h("button", { className: cx("lx-send", stop && "lx-send-stop"), type: stop ? "button" : p.type || "button", disabled: !stop && p.disabled,
      // The second click of a double-click on Send lands here once the box is empty; it must not stop the turn.
      onClick: stop ? function (e) { if (e.detail < 2) p.onStop(); } : p.onClick, "aria-label": label, title: stop ? label : p.title || label },
      h(Icon, { name: "arrowUp", size: p.size || 17, stroke: 2.2 }), h("span", { className: "lx-send-square", "aria-hidden": true }));
  }

  function QueuedMessage(p) {
    function act(icon, label, title, run) { return run && h("button", { type: "button", className: "lx-queued-act", title: title, onClick: run }, h(Icon, { name: icon, size: 12 }), h("span", { className: "lx-queued-label" }, h("span", null, label))); }
    return h("div", { className: cx("lx-queued", p.className), role: "group", "aria-label": "Queued message", style: p.style },
      h("div", { className: "lx-queued-main" },
        h("span", { className: "lx-queued-state" }, h(Icon, { name: "clock", size: 12 }), "Queued"),
        h("div", { className: "lx-queued-bubble" }, p.children)),
      (p.onEdit || p.onSteer) && h("div", { className: "lx-queued-actions" },
        act("pencil", "Edit", "Take it back into the message box", p.onEdit),
        act("steer", p.steerLabel || "Steer", "Stop this turn and send now", p.onSteer)));
  }

  function MessageAction(p) {
    var tip = R.useId();
    return h("button", { type: "button", className: "lx-msg-act", "aria-label": p.label, "aria-describedby": tip, onClick: p.onClick },
      h(Icon, { name: p.icon, size: 14 }),
      h("span", { className: "lx-msg-tip", role: "tooltip", id: tip }, h("strong", null, p.label), p.hint && h("span", null, p.hint)));
  }

  function MessageActions(p) {
    var st = R.useState(""), copied = st[0], setCopied = st[1];
    R.useEffect(function () { if (!copied) return; var t = setTimeout(function () { setCopied(""); }, 1600); return function () { clearTimeout(t); }; }, [copied]);
    function copy() { navigator.clipboard.writeText(p.copyText).then(function () { setCopied("Copied"); }, function () { setCopied("Copy failed"); }); }
    return h("div", { className: cx("lx-msg-actions", p.align === "start" && "lx-msg-actions-start", p.className), style: p.style },
      p.time && h("span", { className: "lx-msg-time" }, p.time),
      p.onFork && h(MessageAction, { icon: "fork", label: "Fork", hint: "Starts a new session with the chat up to here, in the same worktree.", onClick: p.onFork }),
      p.onEdit && h(MessageAction, { icon: "pencil", label: "Edit", hint: "Puts the text in the message box to send as a new message.", onClick: p.onEdit }),
      p.copyText && h(MessageAction, { icon: copied === "Copied" ? "check" : "copy", label: copied || "Copy", onClick: copy }));
  }

  function Quote(p) {
    var st = R.useState(false), open = st[0], setOpen = st[1];
    var words = [h(Icon, { key: "mark", name: "quote", size: 12 }), h("span", { key: "words", title: p.onRemove && p.children }, p.children)];
    if (p.onRemove) return h("li", { className: cx("lx-quote", p.className), style: p.style }, words, h(IconButton, { icon: "x", label: "Remove quote", size: "sm", onClick: p.onRemove }));
    return h("button", { type: "button", className: cx("lx-quote lx-quote-said", p.className), style: p.style, "aria-expanded": open, onClick: function () { setOpen(!open); } }, words);
  }

  function FileTile(p) {
    var mark = p.kind === "folder" ? "folder" : p.kind === "image" ? "image" : "fileText";
    var words = [h(Icon, { key: "mark", name: mark, size: 14 }), h("span", { key: "name" }, p.name), p.size && h("small", { key: "size" }, p.size)];
    return h("li", { className: cx("lx-file", p.small && "lx-file-small", p.className), style: p.style },
      p.onOpen ? h("button", { type: "button", className: p.src ? "lx-file-picture" : "lx-file-tile", "aria-label": "Preview " + p.name, title: p.name, onClick: p.onOpen },
        p.src ? h("img", { src: p.src, alt: "", onError: p.onBroken }) : words) : h("span", { className: "lx-file-tile" }, words),
      p.onRemove && h(IconButton, { icon: "x", label: "Remove " + p.name, onClick: p.onRemove }),
      p.children);
  }

  function ContextPopover(p) {
    var PALETTE = ["lx-ctx-c-blue", "lx-ctx-c-orange", "lx-ctx-c-teal", "lx-ctx-c-warn", "lx-ctx-c-indigo", "lx-ctx-c-muted"];
    function shortN(n) {
      if (n < 1000) return String(n);
      if (n < 100000) return (n / 1000).toFixed(1).replace(/\.0$/, "") + "k";
      if (n < 1000000) return Math.round(n / 1000) + "k";
      return (n / 1000000).toFixed(1).replace(/\.0$/, "") + "M";
    }
    function pctStr(part, whole) {
      if (!(whole > 0)) return "—";
      var v = (part / whole) * 100;
      return (v >= 10 ? String(Math.round(v)) : v.toFixed(1).replace(/\.0$/, "")) + "%";
    }
    function renderBar(u) {
      var pct = u && u.contextPercent;
      if (pct == null || pct <= 0) return h("div", { className: "lx-ctx-bar", "aria-hidden": true });
      var tot = (u.cachedTokens || 0) + (u.uncachedTokens || 0) + (u.outputTokens || 0);
      var segs = tot > 0
        ? [
          { color: "lx-ctx-c-blue", width: (pct * (u.cachedTokens || 0)) / tot },
          { color: "lx-ctx-c-orange", width: (pct * (u.uncachedTokens || 0)) / tot },
          { color: "lx-ctx-c-teal", width: (pct * (u.outputTokens || 0)) / tot }
        ].filter(function (s) { return s.width > 0.2; })
        : [{ color: "lx-ctx-c-blue", width: pct }];
      return h("div", { className: "lx-ctx-bar", role: "progressbar", "aria-valuenow": pct, "aria-valuemin": 0, "aria-valuemax": 100, "aria-label": "Context used" },
        segs.map(function (s, i) { return h("span", { key: s.color, className: "lx-ctx-seg " + s.color, style: { width: Math.min(100, s.width) + "%", animationDelay: (i * 45) + "ms" } }); }));
    }
    function renderBreakdown(u) {
      var tot = u.totalTokens || 0;
      var rows = [
        { color: "lx-ctx-c-blue", label: "Cached tokens", count: u.cachedTokens != null ? shortN(u.cachedTokens) : "—", pct: u.cache, unknown: !u.cacheKnown, title: u.cacheDetail },
        { color: "lx-ctx-c-orange", label: "Uncached input", count: u.uncachedTokens != null ? shortN(u.uncachedTokens) : "—", pct: u.uncachedTokens != null && tot > 0 ? pctStr(u.uncachedTokens, tot) : "unknown", unknown: u.uncachedTokens == null },
        { color: "lx-ctx-c-teal", label: "Output", count: u.outputTokens != null ? shortN(u.outputTokens) : "—", pct: u.outputTokens != null && tot > 0 ? pctStr(u.outputTokens, tot) : "unknown", unknown: u.outputTokens == null }
      ];
      return h("div", { className: "lx-ctx-list" }, rows.map(function (r) {
        return h("div", { key: r.label, className: "lx-ctx-row", title: r.title },
          h("span", { className: "lx-ctx-swatch " + r.color, "aria-hidden": true }),
          h("span", { className: "lx-ctx-row-label" }, r.label),
          h("span", { className: "lx-ctx-row-count", "data-unknown": r.unknown || undefined }, r.count),
          h("span", { className: "lx-ctx-row-pct", "data-unknown": r.unknown || undefined }, r.pct));
      }));
    }

    var st = R.useState(!!p.defaultOpen), open = st[0], setOpen = st[1];
    var exp = R.useState(null), expanded = exp[0], setExpanded = exp[1];
    var rootRef = R.useRef(null), triggerRef = R.useRef(null);
    R.useEffect(function () {
      if (!open) return;
      function onPointer(e) { if (rootRef.current && !rootRef.current.contains(e.target)) setOpen(false); }
      function onKey(e) { if (e.key === "Escape") { setOpen(false); if (triggerRef.current) triggerRef.current.focus(); } }
      document.addEventListener("mousedown", onPointer);
      document.addEventListener("keydown", onKey);
      return function () { document.removeEventListener("mousedown", onPointer); document.removeEventListener("keydown", onKey); };
    }, [open]);

    var jobs = p.jobs || null;
    var multi = !!(jobs && jobs.length > 1);
    var single = p.usage || (jobs && jobs[0] && jobs[0].usage) || null;
    var rowTotal = (jobs || []).reduce(function (sum, j) { return sum + (j.usage.counted || 0); }, 0);
    var usedTotal = Math.max(p.totalUsed || 0, rowTotal);
    var limit = p.limit;
    var limitPct = limit && limit > 0 ? Math.min(100, Math.round((usedTotal / limit) * 100)) : null;
    var triggerPct = multi ? limitPct : (single && single.contextPercent != null ? single.contextPercent : limitPct);
    var tone = triggerPct == null ? "unknown" : triggerPct >= 90 ? "danger" : triggerPct >= 75 ? "warn" : "ok";
    var triggerTitle = multi
      ? "Tokens: " + usedTotal.toLocaleString() + (limit ? " / " + limit.toLocaleString() + " (" + limitPct + "%)" : "") + " · " + jobs.length + " jobs"
      : single ? "Context: " + single.context + " · Cache: " + single.cache + " · Tokens: " + single.tokens : "Context: unknown";

    return h("div", { className: cx("lx-ctx-pop", p.className), style: p.style, ref: rootRef },
      h("button", {
        ref: triggerRef, type: "button", className: "lx-ctx-trigger", "aria-label": triggerTitle, title: triggerTitle,
        "aria-haspopup": "dialog", "aria-expanded": open, onClick: function () { setOpen(function (was) { return !was; }); }
      }, h("span", { className: "lx-ctx-capsule", "aria-hidden": true },
        h("span", { className: "lx-ctx-capsule-fill", "data-tone": tone, style: triggerPct != null ? { width: Math.max(0, Math.min(100, triggerPct)) + "%" } : undefined }))),
      open && h("div", { className: "lx-ctx-panel", role: "dialog", "aria-label": multi ? "Task tokens and context" : "Context usage" },
        multi && jobs ? h(R.Fragment, null,
          h("header", { className: "lx-ctx-head" },
            h("h3", null, "Context & tokens"),
            h("div", { className: "lx-ctx-summary" },
              h("strong", null, limitPct != null ? limitPct + "% of limit" : usedTotal.toLocaleString() + " counted"),
              h("span", null, limit ? shortN(usedTotal) + " / " + shortN(limit) : jobs.length + " jobs")),
            limit && limit > 0
              ? h("div", { className: "lx-ctx-bar", role: "progressbar", "aria-valuenow": limitPct || 0, "aria-valuemin": 0, "aria-valuemax": 100, "aria-label": "Task token limit used" },
                jobs.map(function (row, idx) {
                  var share = row.usage.counted ? (row.usage.counted / limit) * 100 : 0;
                  return share > 0.2 ? h("span", { key: row.id, className: "lx-ctx-seg " + PALETTE[idx % PALETTE.length], style: { width: Math.min(100, share) + "%", animationDelay: (idx * 45) + "ms" } }) : null;
                }))
              : h("div", { className: "lx-ctx-bar", "aria-hidden": true })),
          h("div", { className: "lx-ctx-jobs" }, jobs.map(function (row, idx) {
            var isOpen = expanded === row.id;
            var color = PALETTE[idx % PALETTE.length];
            return h("div", { key: row.id, className: "lx-ctx-job-item", "data-job-usage": row.id },
              h("button", { type: "button", className: "lx-ctx-job-btn", "aria-expanded": isOpen, onClick: function () { setExpanded(isOpen ? null : row.id); } },
                h("span", { className: "lx-ctx-job-top" },
                  h(Icon, { name: "chevronRight", size: 13, className: "lx-ctx-job-chev" }),
                  h("span", { className: "lx-ctx-swatch " + color, "aria-hidden": true }),
                  h("span", { className: "lx-ctx-job-name" }, h("strong", null, row.title), h("span", null, row.agent)),
                  h("span", { className: "lx-ctx-job-tok", "data-unknown": !row.usage.tokensKnown || undefined }, row.usage.tokens)),
                h("span", { className: "lx-ctx-job-sub" },
                  h("span", { title: row.usage.contextDetail, "data-unknown": !row.usage.contextKnown || undefined }, "Context " + row.usage.context),
                  h("span", { title: row.usage.cacheDetail, "data-unknown": !row.usage.cacheKnown || undefined }, "Cache " + row.usage.cache))),
              isOpen && h("div", { className: "lx-ctx-job-detail" }, renderBar(row.usage), renderBreakdown(row.usage)));
          })),
          limit != null && limit > 0 && h("div", { className: "lx-ctx-list" },
            h("div", { className: "lx-ctx-row" },
              h("span", { className: "lx-ctx-swatch lx-ctx-c-free", "aria-hidden": true }),
              h("span", { className: "lx-ctx-row-label" }, "Remaining limit"),
              h("span", { className: "lx-ctx-row-count" }, shortN(Math.max(0, limit - usedTotal))),
              h("span", { className: "lx-ctx-row-pct" }, Math.max(0, 100 - (limitPct || 0)) + "%"))))
        : single ? h(R.Fragment, null,
          h("header", { className: "lx-ctx-head" },
            h("h3", null, "Context"),
            h("div", { className: "lx-ctx-summary", title: single.contextDetail },
              h("strong", null, single.contextPercent != null ? single.contextPercent + "% used" : "Context unknown"),
              h("span", { "data-unknown": !single.contextKnown || undefined }, single.contextShort)),
            renderBar(single)),
          renderBreakdown(single),
          h("div", { className: "lx-ctx-list" },
            single.freeContext != null && h("div", { className: "lx-ctx-row" },
              h("span", { className: "lx-ctx-swatch lx-ctx-c-free", "aria-hidden": true }),
              h("span", { className: "lx-ctx-row-label" }, "Free space"),
              h("span", { className: "lx-ctx-row-count" }, shortN(single.freeContext)),
              h("span", { className: "lx-ctx-row-pct" }, single.freeContextPercent + "%")),
            h("div", { className: "lx-ctx-row", "data-job-usage": jobs && jobs[0] ? jobs[0].id : undefined },
              h("span", { className: "lx-ctx-swatch lx-ctx-c-muted", "aria-hidden": true }),
              h("span", { className: "lx-ctx-row-label" }, "Tokens counted"),
              h("span", { className: "lx-ctx-row-count", "data-unknown": !single.tokensKnown || undefined }, single.tokens),
              h("span", { className: "lx-ctx-row-pct" }, limitPct != null ? limitPct + "%" : "—")),
            limit != null && limit > 0 && h("div", { className: "lx-ctx-row" },
              h("span", { className: "lx-ctx-swatch lx-ctx-c-free", "aria-hidden": true }),
              h("span", { className: "lx-ctx-row-label" }, "Remaining limit"),
              h("span", { className: "lx-ctx-row-count" }, shortN(Math.max(0, limit - usedTotal))),
              h("span", { className: "lx-ctx-row-pct" }, Math.max(0, 100 - (limitPct || 0)) + "%"))))
        : h("header", { className: "lx-ctx-head" },
          h("h3", null, "Context"),
          h("div", { className: "lx-ctx-summary" }, h("strong", null, "Context unknown"), h("span", null, "No turns yet")))));
  }

  window.Legos = Object.assign(window.Legos || {}, { Icon: Icon, Button: Button, IconButton: IconButton, Switch: Switch, Select: Select, Status: Status, AgentMark: AgentMark, AgentCharacter: AgentCharacter, ChatCorner: ChatCorner, Field: Field, Segmented: Segmented, Choice: Choice, Combobox: Combobox, Kbd: Kbd, Tag: Tag, Meter: Meter, Checklist: Checklist, GoalCard: GoalCard, DiffView: DiffView, SendButton: SendButton, QueuedMessage: QueuedMessage, FileTile: FileTile, Quote: Quote, ContextPopover: ContextPopover, MessageActions: MessageActions, ComposerChip: ComposerChip, ComposerMenu: ComposerMenu, AgentPicker: AgentPicker, EffortPicker: EffortPicker, WorkContext: WorkContext, QuickReplies: QuickReplies, UpdateCard: UpdateCard, TourHint: TourHint });
})();
