const page = document.body.dataset.page;

function toast(message) {
  const node = document.getElementById("toast");
  if (!node) return;
  node.textContent = message;
  node.hidden = false;
  clearTimeout(toast._t);
  toast._t = setTimeout(() => { node.hidden = true; }, 2400);
}

async function api(url, options) {
  const response = await fetch(url, options);
  const text = await response.text();
  let data = {};
  if (text) {
    try { data = JSON.parse(text); } catch { data = { error: text }; }
  }
  if (!response.ok) {
    throw new Error(data.error || "Falha na requisição");
  }
  return data;
}

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text != null) node.textContent = text;
  return node;
}

function fmtNum(n) {
  const num = Number(n || 0);
  if (num >= 1_000_000) return `${(num / 1_000_000).toFixed(1)}M`;
  if (num >= 10_000) return `${(num / 1_000).toFixed(1)}k`;
  if (num >= 1_000) return num.toLocaleString("pt-BR");
  return String(num);
}

async function copyText(text, msg = "Copiado para a área de transferência") {
  await navigator.clipboard.writeText(text);
  toast(msg);
}

function extractVariablesJs(promptText) {
  const vars = [];
  const seen = new Set();
  for (const rawLine of (promptText || "").split("\n")) {
    let line = rawLine;
    const trimmed = line.trimStart();
    if (/^[-*]\s*\[[ xX]\]/.test(trimmed)) {
      line = trimmed.replace(/^[-*]\s*\[[ xX]\]/, "");
    }
    const regex = /\[([^\[\]\n]{2,90})\](?!\()/g;
    let m;
    while ((m = regex.exec(line)) !== null) {
      const token = m[1].trim();
      if (!token || token.toLowerCase() === "x" || /^\d+$/.test(token)) continue;
      if (!seen.has(token)) {
        seen.add(token);
        vars.push(token);
      }
    }
  }
  return vars;
}

/* ============================================================================
   BUSCA GLOBAL & STATUS DA SIDEBAR EM TODAS AS PÁGINAS
   ============================================================================ */
(function initGlobalShell() {
  const searchForm = document.getElementById("global-search-form");
  const searchInput = document.getElementById("global-search");
  if (searchForm && searchInput) {
    searchForm.addEventListener("submit", (e) => {
      e.preventDefault();
      const q = searchInput.value.trim();
      if (page === "history") {
        const localQ = document.getElementById("q");
        if (localQ) {
          localQ.value = q;
          localQ.dispatchEvent(new Event("input"));
          return;
        }
      }
      location.href = q ? `/historico?q=${encodeURIComponent(q)}` : "/historico";
    });
  }

  const sideStatus = document.getElementById("side-llama-status");
  if (sideStatus && page !== "dashboard" && page !== "new") {
    api("/api/providers").then((data) => {
      const llama = (data.providers || []).find((p) => p.id === "llama");
      sideStatus.replaceChildren();
      const dot = el("span", llama?.available ? "live-dot" : "live-dot off");
      sideStatus.append(dot);
      sideStatus.append(
        document.createTextNode(
          llama?.available
            ? `Llama.cpp online · ${llama.model || "local"}`
            : "Llama.cpp offline"
        )
      );
    }).catch(() => {});
  }
})();

/* ============================================================================
   MOTOR DE GRÁFICOS VETORIAIS SVG (FIXOS + TEMPO REAL)
   ============================================================================ */
const SVG_NS = "http://www.w3.org/2000/svg";

function svgEl(tag, attrs = {}) {
  const node = document.createElementNS(SVG_NS, tag);
  for (const [k, v] of Object.entries(attrs)) {
    node.setAttribute(k, String(v));
  }
  return node;
}

function renderAreaChart(container, points, opts = {}) {
  if (!container) return;
  container.replaceChildren();
  const W = 380;
  const H = opts.height || 170;
  const padL = 34;
  const padR = 12;
  const padT = 14;
  const padB = 26;
  const plotW = W - padL - padR;
  const plotH = H - padT - padB;

  const safePoints = points.length
    ? points
    : [{ label: "Hoje", value: 0, tip: "Sem dados ainda" }];

  const rawMax = Math.max(...safePoints.map((p) => Number(p.value || 0)), opts.minMax || 4);
  const maxVal = rawMax <= 0 ? 4 : Math.ceil(rawMax * 1.15);

  const svg = svgEl("svg", {
    viewBox: `0 0 ${W} ${H}`,
    class: "svg-chart",
    style: `height:${H}px`,
  });

  const gradId = `areaGrad_${Math.random().toString(36).slice(2, 8)}`;
  const defs = svgEl("defs");
  const grad = svgEl("linearGradient", { id: gradId, x1: "0", y1: "0", x2: "0", y2: "1" });
  grad.append(
    svgEl("stop", { offset: "0%", "stop-color": opts.color || "#3574f2", "stop-opacity": "0.28" }),
    svgEl("stop", { offset: "100%", "stop-color": opts.color || "#3574f2", "stop-opacity": "0.02" })
  );
  defs.append(grad);
  svg.append(defs);

  // Linhas horizontais de grade
  const steps = 4;
  for (let i = 0; i <= steps; i++) {
    const y = padT + (plotH / steps) * i;
    const val = ((maxVal * (steps - i)) / steps);
    svg.append(
      svgEl("line", {
        x1: padL,
        y1: y,
        x2: W - padR,
        y2: y,
        stroke: "#e6ecf5",
        "stroke-width": "1",
      })
    );
    const lbl = svgEl("text", {
      x: padL - 6,
      y: y + 4,
      "text-anchor": "end",
      fill: "#64748b",
      "font-size": "10",
    });
    lbl.textContent = opts.decimals ? val.toFixed(1) : fmtNum(Math.round(val));
    svg.append(lbl);
  }

  const coords = safePoints.map((p, idx) => {
    const x = safePoints.length === 1
      ? padL + plotW / 2
      : padL + (idx / (safePoints.length - 1)) * plotW;
    const ratio = Math.min(1, Math.max(0, Number(p.value || 0) / maxVal));
    const y = padT + plotH - ratio * plotH;
    return { x, y, ...p };
  });

  // Curva suave cúbica
  let d = `M ${coords[0].x.toFixed(1)} ${coords[0].y.toFixed(1)}`;
  for (let i = 0; i < coords.length - 1; i++) {
    const curr = coords[i];
    const next = coords[i + 1];
    const cpx = ((curr.x + next.x) / 2).toFixed(1);
    d += ` C ${cpx} ${curr.y.toFixed(1)}, ${cpx} ${next.y.toFixed(1)}, ${next.x.toFixed(1)} ${next.y.toFixed(1)}`;
  }

  if (coords.length > 1) {
    const areaD = `${d} L ${coords[coords.length - 1].x.toFixed(1)} ${(padT + plotH).toFixed(1)} L ${coords[0].x.toFixed(1)} ${(padT + plotH).toFixed(1)} Z`;
    svg.append(svgEl("path", { d: areaD, fill: `url(#${gradId})` }));
    svg.append(
      svgEl("path", {
        d,
        fill: "none",
        stroke: opts.color || "#3574f2",
        "stroke-width": "2.4",
        "stroke-linecap": "round",
      })
    );
  }

  coords.forEach((pt, idx) => {
    const circle = svgEl("circle", {
      cx: pt.x.toFixed(1),
      cy: pt.y.toFixed(1),
      r: "3.5",
      fill: "#ffffff",
      stroke: opts.color || "#3574f2",
      "stroke-width": "2.2",
    });
    const title = svgEl("title");
    title.textContent = pt.tip || `${pt.label}: ${pt.value}`;
    circle.append(title);
    svg.append(circle);

    // Exibe rótulos X sem encavalar
    const stride = coords.length > 8 ? 2 : 1;
    if (idx % stride === 0 || idx === coords.length - 1) {
      const xl = svgEl("text", {
        x: pt.x.toFixed(1),
        y: H - 7,
        "text-anchor": "middle",
        fill: "#64748b",
        "font-size": "10",
      });
      xl.textContent = pt.label;
      svg.append(xl);
    }
  });

  container.append(svg);
}

function renderVerticalBars(container, items) {
  if (!container) return;
  container.replaceChildren();
  const W = 380;
  const H = 170;
  const padL = 38;
  const padR = 10;
  const padT = 14;
  const padB = 26;
  const plotW = W - padL - padR;
  const plotH = H - padT - padB;

  const list = items.length
    ? items
    : [{ label: "Hoje", inVal: 0, outVal: 0, tip: "0 tokens" }];

  const rawMax = Math.max(...list.map((i) => Number(i.inVal || 0) + Number(i.outVal || 0)), 100);
  const maxVal = Math.ceil(rawMax * 1.12);

  const svg = svgEl("svg", { viewBox: `0 0 ${W} ${H}`, class: "svg-chart" });

  const steps = 4;
  for (let i = 0; i <= steps; i++) {
    const y = padT + (plotH / steps) * i;
    const val = Math.round((maxVal * (steps - i)) / steps);
    svg.append(
      svgEl("line", {
        x1: padL,
        y1: y,
        x2: W - padR,
        y2: y,
        stroke: "#e6ecf5",
        "stroke-width": "1",
      })
    );
    const lbl = svgEl("text", {
      x: padL - 6,
      y: y + 4,
      "text-anchor": "end",
      fill: "#64748b",
      "font-size": "10",
    });
    lbl.textContent = fmtNum(val);
    svg.append(lbl);
  }

  const slotW = plotW / list.length;
  const barW = Math.min(22, Math.max(8, slotW * 0.52));

  list.forEach((item, idx) => {
    const total = Number(item.inVal || 0) + Number(item.outVal || 0);
    const outH = (Number(item.outVal || 0) / maxVal) * plotH;
    const inH = (Number(item.inVal || 0) / maxVal) * plotH;
    const x = padL + idx * slotW + (slotW - barW) / 2;

    const yOut = padT + plotH - outH;
    const yIn = yOut - inH;

    // Barra base: tokens de saída (#2563eb) + topo: tokens de entrada (#93c5fd)
    const g = svgEl("g");
    if (total > 0) {
      if (outH > 0) {
        g.append(
          svgEl("rect", {
            x: x.toFixed(1),
            y: yOut.toFixed(1),
            width: barW.toFixed(1),
            height: Math.max(2, outH).toFixed(1),
            rx: "3",
            fill: "#2563eb",
          })
        );
      }
      if (inH > 0) {
        g.append(
          svgEl("rect", {
            x: x.toFixed(1),
            y: yIn.toFixed(1),
            width: barW.toFixed(1),
            height: Math.max(2, inH).toFixed(1),
            rx: "3",
            fill: "#60a5fa",
          })
        );
      }
    } else {
      g.append(
        svgEl("rect", {
          x: x.toFixed(1),
          y: (padT + plotH - 2).toFixed(1),
          width: barW.toFixed(1),
          height: "2",
          fill: "#cbd5e1",
        })
      );
    }

    const title = svgEl("title");
    title.textContent = item.tip || `${item.label}: ${fmtNum(total)} tokens`;
    g.append(title);
    svg.append(g);

    const stride = list.length > 8 ? 2 : 1;
    if (idx % stride === 0 || idx === list.length - 1) {
      const xl = svgEl("text", {
        x: (x + barW / 2).toFixed(1),
        y: H - 7,
        "text-anchor": "middle",
        fill: "#64748b",
        "font-size": "10",
      });
      xl.textContent = item.label;
      svg.append(xl);
    }
  });

  container.append(svg);
}

function renderComparativeBars(container, rows) {
  if (!container) return;
  container.replaceChildren();
  if (!rows.length) {
    container.append(el("p", "meta", "Ainda sem histórico suficiente para comparar."));
    return;
  }
  const maxCount = Math.max(...rows.map((r) => Number(r.count || 0)), 1);
  for (const row of rows.slice(0, 5)) {
    const item = el("div", "comp-row");
    const name = el("div", "comp-name", row.label);
    name.title = row.tooltip || row.label;

    const track = el("div", "comp-track");
    const fill = el("div", "comp-fill");
    const widthPct = Math.max(6, Math.round((Number(row.count || 0) / maxCount) * 100));
    fill.style.width = `${widthPct}%`;
    track.append(fill);

    const right = el("div", "comp-num", row.rightText || `${row.count}`);
    item.append(name, track, right);
    container.append(item);
  }
}

function renderDonut(container, slices, centerMain, centerSub) {
  if (!container) return;
  container.replaceChildren();

  const legend = el("div", "donut-legend");
  const total = slices.reduce((acc, s) => acc + Number(s.value || 0), 0);

  for (const s of slices) {
    const pct = total > 0 ? Math.round((Number(s.value || 0) / total) * 100) : 0;
    const row = el("div", "legend-item");
    const left = el("div", "legend-left");
    const dot = el("span", "legend-dot");
    dot.style.background = s.color;
    left.append(dot, el("span", null, s.label));
    row.append(left, el("strong", null, `${pct}%`));
    legend.append(row);
  }

  const size = 122;
  const r = 44;
  const cx = size / 2;
  const cy = size / 2;
  const circ = 2 * Math.PI * r;

  const svg = svgEl("svg", { viewBox: `0 0 ${size} ${size}`, width: size, height: size });
  svg.append(
    svgEl("circle", {
      cx,
      cy,
      r,
      fill: "none",
      stroke: "#e9eef6",
      "stroke-width": "15",
    })
  );

  if (total > 0) {
    let offset = 0;
    for (const s of slices) {
      const val = Number(s.value || 0);
      if (val <= 0) continue;
      const len = (val / total) * circ;
      const seg = svgEl("circle", {
        cx,
        cy,
        r,
        fill: "none",
        stroke: s.color,
        "stroke-width": "15",
        "stroke-dasharray": `${len.toFixed(2)} ${(circ - len).toFixed(2)}`,
        "stroke-dashoffset": (-offset).toFixed(2),
        transform: `rotate(-90 ${cx} ${cy})`,
      });
      const title = svgEl("title");
      title.textContent = `${s.label}: ${val}`;
      seg.append(title);
      svg.append(seg);
      offset += len;
    }
  }

  const mainTxt = svgEl("text", {
    x: cx,
    y: cy + 2,
    "text-anchor": "middle",
    fill: "#0f172a",
    "font-size": "15",
    "font-weight": "700",
  });
  mainTxt.textContent = centerMain;
  svg.append(mainTxt);

  if (centerSub) {
    const subTxt = svgEl("text", {
      x: cx,
      y: cy + 16,
      "text-anchor": "middle",
      fill: "#64748b",
      "font-size": "9.5",
    });
    subTxt.textContent = centerSub;
    svg.append(subTxt);
  }

  container.append(legend, svg);
}

/* ============================================================================
   PÁGINA: DASHBOARD & ANALYTICS EM TEMPO REAL (/dashboard)
   ============================================================================ */
if (page === "dashboard") {
  const rtHistory = [];
  let latestSnapshot = null;

  const trendMode = document.getElementById("trend-mode");
  const tokensMode = document.getElementById("tokens-mode");
  const compMode = document.getElementById("comp-mode");

  function paintStaticCharts(data) {
    if (!data) return;
    const k = data.kpis || {};
    document.getElementById("kpi-total-gen").textContent = fmtNum(k.total_generations);
    document.getElementById("kpi-segments-sub").textContent = `${fmtNum(k.total_segments)} segmentos gerados`;
    document.getElementById("kpi-avg-score").textContent = `${Number(k.avg_score || 0).toFixed(1)}/10`;
    document.getElementById("kpi-approval-sub").textContent = `${k.approval_rate_pct ?? 100}% aprovados pelas regras e pelo perfil`;
    document.getElementById("kpi-total-tokens").textContent = fmtNum(k.tokens_total);
    document.getElementById("kpi-tokens-split").textContent = `${fmtNum(k.tokens_input)} in · ${fmtNum(k.tokens_output)} out`;
    document.getElementById("kpi-top-ai").textContent = k.top_provider || "Llama.cpp";
    document.getElementById("kpi-local-pct").textContent = `${k.local_free_pct ?? 100}% execuções locais gratuitas`;
    document.getElementById("kpi-refinements").textContent = fmtNum(k.total_refinements);
    document.getElementById("kpi-active-jobs").textContent = `${k.active_generations || 0} ativo(s) agora`;

    // 1. Curva Evolutiva
    if (trendMode.value === "recent" && (data.recent_generations || []).length) {
      const rev = [...data.recent_generations].reverse();
      renderAreaChart(
        document.getElementById("chart-trend"),
        rev.map((g, idx) => ({
          label: `#${idx + 1}`,
          value: Number(g.score || 0),
          tip: `${g.titulo} — Nota: ${g.score ?? "pendente"}/10`,
        })),
        { decimals: true, minMax: 10, color: "#3574f2" }
      );
    } else {
      renderAreaChart(
        document.getElementById("chart-trend"),
        (data.daily_series || []).map((d) => ({
          label: d.label,
          value: Number(d.generations || 0),
          tip: `${d.label}: ${d.generations} projeto(s) · Nota média ${d.avg_score || "-"}`,
        })),
        { minMax: 5, color: "#3574f2" }
      );
    }

    // 2. Barras Verticais de Tokens
    if (tokensMode.value === "daily") {
      renderVerticalBars(
        document.getElementById("chart-tokens"),
        (data.daily_series || []).map((d) => ({
          label: d.label,
          inVal: d.tokens_in,
          outVal: d.tokens_out,
          tip: `${d.label}: ${fmtNum(d.tokens_in)} entrada + ${fmtNum(d.tokens_out)} saída`,
        }))
      );
    } else {
      const rev = [...(data.recent_generations || [])].reverse();
      renderVerticalBars(
        document.getElementById("chart-tokens"),
        rev.map((g, idx) => ({
          label: `P${idx + 1}`,
          inVal: g.tokens_in,
          outVal: g.tokens_out,
          tip: `${g.titulo} (${g.model || g.provider_id}): ${fmtNum(g.tokens_in)} in + ${fmtNum(g.tokens_out)} out`,
        }))
      );
    }

    // 3. Barras Horizontais Comparativas
    if (compMode.value === "skills") {
      renderComparativeBars(
        document.getElementById("chart-comparative"),
        (data.skills_usage || []).map((s) => ({
          label: s.label,
          count: s.count,
          rightText: `${s.count} (${s.avg_score ?? "-"})`,
          tooltip: `${s.label} — ${s.count} geração(ões), média ${s.avg_score ?? "-"}/10`,
        }))
      );
    } else {
      renderComparativeBars(
        document.getElementById("chart-comparative"),
        (data.models_usage || []).map((m) => ({
          label: m.model,
          count: m.count,
          rightText: `${m.pct}%`,
          tooltip: `${m.model} (${m.provider_id}) — ${m.count} uso(s), ${fmtNum(m.tokens)} tokens`,
        }))
      );
    }

    // 4. Donut 1 — Qual IA está sendo mais usada
    const provColors = { llama: "#3574f2", gemini: "#0ea5e9", deepseek: "#64748b" };
    const provList = data.providers_usage || [];
    document.getElementById("donut-ai-total").textContent = `${fmtNum(k.total_generations)} usos`;
    renderDonut(
      document.getElementById("chart-donut-ai"),
      provList.map((p) => ({
        label: p.name,
        value: p.count,
        color: provColors[p.id] || "#94a3b8",
      })),
      `${k.local_free_pct ?? 100}%`,
      "Llama.cpp"
    );

    // 5. Donut 2 — Qualidade & Status das Auditorias
    const qb = data.quality_breakdown || {};
    renderDonut(
      document.getElementById("chart-donut-quality"),
      [
        { label: "Aprovados (≥7)", value: qb.approved || 0, color: "#10b981" },
        { label: "Em execução", value: qb.in_progress || 0, color: "#3574f2" },
        { label: "Atenção (<7)", value: qb.below_cut || 0, color: "#f59e0b" },
        { label: "Falha/Parado", value: qb.failed || 0, color: "#ef4444" },
      ],
      `${k.approval_rate_pct ?? 100}%`,
      "qualidade"
    );

    // 6. Tabela de Gerações Recentes
    const tbody = document.getElementById("dash-recent-tbody");
    tbody.replaceChildren();
    const recents = data.recent_generations || [];
    if (!recents.length) {
      const tr = el("tr");
      const td = el("td", "meta", "Nenhum prompt gerado ainda. Clique em '+ Novo Prompt' para criar o primeiro.");
      td.colSpan = 6;
      tr.append(td);
      tbody.append(tr);
    } else {
      const statusLabels = {
        pending: "na fila",
        processing: "gerando",
        paused: "pausada",
        cancelled: "parada",
        done: "pronta",
        failed: "falhou",
      };
      for (const g of recents) {
        const tr = el("tr");
        const tdTitle = el("td");
        const link = el("a", null, g.titulo);
        link.href = `/g/${g.id}`;
        link.style.color = "var(--blue-dark)";
        link.style.fontWeight = "600";
        tdTitle.append(link);

        const tdModel = el("td", null, `${g.provider_id}${g.model ? " · " + g.model : ""}`);
        const tdSkill = el("td", null, g.skill_id || "auto");
        const tdTok = el("td", null, fmtNum(g.tokens_total));
        const tdScore = el("td", "score", g.score == null ? "—" : `${g.score}/10`);
        const tdSt = el("td");
        tdSt.append(el("span", `status ${g.status}`, statusLabels[g.status] || g.status));

        tr.append(tdTitle, tdModel, tdSkill, tdTok, tdScore, tdSt);
        tbody.append(tr);
      }
    }
  }

  function paintRealtime(data) {
    const llama = data.realtime?.llama || {};
    const jobs = data.realtime?.active_jobs || [];
    const sideStatus = document.getElementById("side-llama-status");
    if (sideStatus) {
      sideStatus.replaceChildren();
      sideStatus.append(el("span", llama.online ? "live-dot pulse" : "live-dot off"));
      sideStatus.append(
        document.createTextNode(
          llama.online
            ? `Llama.cpp · ${llama.model || "online"}`
            : "Llama.cpp offline"
        )
      );
    }

    const rtPill = document.getElementById("rt-status-pill");
    const rtCaption = document.getElementById("rt-caption");
    const signalVal = Number(llama.decoded_tokens || 0)
      + Number(llama.prompt_done || 0)
      + (jobs.length * 25);

    const nowLabel = new Date().toLocaleTimeString("pt-BR", {
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
    });
    rtHistory.push({
      label: nowLabel.slice(3),
      value: llama.processing ? Math.max(10, Number(llama.decoded_tokens || 0)) : jobs.length * 15,
      tip: llama.processing
        ? `${nowLabel} — Decodificando ${llama.decoded_tokens} tokens (${llama.model})`
        : `${nowLabel} — ${jobs.length} job(s) ativo(s)`,
    });
    if (rtHistory.length > 14) rtHistory.shift();

    if (!llama.online) {
      rtPill.className = "pill reg";
      rtPill.textContent = "Offline";
      rtCaption.textContent = "Servidor Llama.cpp não detectado nas portas locais.";
    } else if (llama.processing || jobs.length > 0) {
      rtPill.className = "pill warn";
      rtPill.textContent = "Processando ao vivo";
      const jobMsg = jobs[0]?.progress || `${llama.model}: ${llama.decoded_tokens} tokens gerados`;
      rtCaption.textContent = jobMsg;
    } else {
      rtPill.className = "pill ok";
      rtPill.textContent = `Pronto · ${llama.model || "Llama.cpp"}`;
      rtCaption.textContent = `Servidor ativo em ${llama.base_url} · aguardando geração (${signalVal >= 0 ? "0 jobs na fila" : ""}).`;
    }

    renderAreaChart(document.getElementById("chart-realtime"), rtHistory, {
      height: 145,
      minMax: 50,
      color: llama.processing ? "#059669" : "#3574f2",
    });

    document.getElementById("dash-last-sync").textContent = `Atualizado às ${nowLabel}`;
  }

  async function refreshDashboard() {
    try {
      const data = await api("/api/analytics");
      latestSnapshot = data;
      paintStaticCharts(data);
      paintRealtime(data);
    } catch (err) {
      document.getElementById("dash-last-sync").textContent = err.message;
    }
  }

  [trendMode, tokensMode, compMode].forEach((sel) => {
    sel.addEventListener("change", () => paintStaticCharts(latestSnapshot));
  });

  refreshDashboard();
  setInterval(refreshDashboard, 2000);
}

/* ============================================================================
   TEMPLATES INICIAIS & PÁGINA NOVO PROMPT (/)
   ============================================================================ */
const STARTER_TEMPLATES = {
  enterprise: {
    titulo: "Plataforma SaaS B2B Multi-Tenant com Criptografia Militar e RLS",
    contexto: "Público: empresas médias e grandes que exigem isolamento estrito de dados, trilha de auditoria e alta disponibilidade.\nObjetivo: projetar arquitetura completa Clean Architecture + PostgreSQL com Row-Level Security (RLS) forçado, Envelope Encryption (AES-256-GCM + Argon2id), billing idempotente por webhooks assinados e frontend SSR/PWA.\nFormato: blueprint modular compatível com o kit ai-enterprise-architect (AGENT_INDEX, ADRs, Schema SQL e contratos validáveis).\nRestrições: zero segredos hardcoded, proibir algoritmos legados (MD5/SHA1/ECB) e exigir validação automática em scripts/validate_security.py.",
    tom: "arquitetural, rigoroso e orientado a produção crítica",
    skill: "seguranca-cripto-militar",
    profile: "arquiteto-enterprise",
  },
  codigo: {
    titulo: "API de controle de estoque e pedidos para pequenas lojas",
    contexto: "Público: desenvolvedores criando um SaaS B2B simples para lojistas.\nObjetivo: projetar e implementar backend confiável com controle transacional de estoque, alertas de reposição e histórico de movimentações.\nFormato: arquitetura de API REST, schema PostgreSQL e suíte de testes de borda.\nRestrições: proibir código incompleto com TODO, tratar concorrência na baixa de estoque e validar todas as entradas.",
    tom: "técnico, objetivo e rigoroso",
    skill: "codigo-arquitetura",
    profile: "universal",
  },
  copy: {
    titulo: "Página de vendas para consultoria de organização financeira pessoal",
    contexto: "Público: profissionais autônomos que ganham entre R$ 5 mil e R$ 15 mil mas terminam o mês sem reserva.\nObjetivo: converter visitantes frios e mornos em diagnóstico gratuito de 20 minutos via WhatsApp.\nFormato: copy completa de landing page + 3 mensagens de acompanhamento.\nRestrições: proibir promessas irreais de enriquecimento rápido e evitar jargão bancário difícil.",
    tom: "empático, direto e confiável",
    skill: "copy-conteudo-seo",
    profile: "universal",
  },
  curso: {
    titulo: "Minicurso prático de IA Local com Llama.cpp para iniciantes",
    contexto: "Público: pessoas curiosas e profissionais não-programadores que querem rodar modelos localmente no PC com privacidade.\nObjetivo: ensinar passo a passo desde escolher o modelo GGUF até criar bons prompts práticos.\nFormato: ementa em 4 aulas curtas com analogias simples, exercícios práticos e gabarito.\nRestrições: explicar toda sigla técnica na primeira vez que aparecer.",
    tom: "didático, claro e encorajador",
    skill: "educacao-didatica",
    profile: "universal",
  },
  agente: {
    titulo: "Assistente de triagem e agendamento para clínica odontológica no WhatsApp",
    contexto: "Público: pacientes buscando avaliação, urgência ou limpeza odontológica.\nObjetivo: acolher o paciente, identificar se é urgência, coletar disponibilidade de horário e encaminhar para a recepcionista.\nFormato: System Prompt blindado com regras de atendimento, limites éticos e testes adversariais.\nRestrições: jamais dar diagnóstico clínico, não inventar preços e escalar imediatamente casos de dor aguda.",
    tom: "acolhedor, ágil e profissional",
    skill: "agentes-automacao",
    profile: "agente-system",
  },
  negocio: {
    titulo: "Plano de lançamento e precificação de micro-SaaS para contadores",
    contexto: "Público: escritórios contábeis pequenos com 2 a 10 colaboradores que perdem tempo cobrando documentos de clientes.\nObjetivo: validar oferta inicial, definir modelo de assinatura em 3 faixas e estruturar aquisição dos primeiros 30 clientes.\nFormato: diagnóstico de posicionamento, matriz de priorização 30/60/90 dias e métricas de retenção.\nRestrições: orçamento enxuto (sem mídia paga cara no início).",
    tom: "estratégico e pragmático",
    skill: "estrategia-negocios",
    profile: "raciocinio-profundo",
  },
};

if (page === "new") {
  const select = document.getElementById("provider");
  const modelSelect = document.getElementById("model");
  const detail = document.getElementById("provider-detail");
  const errorBox = document.getElementById("form-error");
  const skillSelect = document.getElementById("skill_id");
  const skillDetail = document.getElementById("skill-detail");
  const profileSelect = document.getElementById("target_profile");
  const profileDetail = document.getElementById("profile-detail");
  const tituloInput = document.getElementById("titulo");
  const contextoInput = document.getElementById("contexto");
  const tomInput = document.getElementById("tom");
  const quickTestBtn = document.getElementById("quick-test-btn");

  let providers = [];
  let modelCatalog = [];
  let skillsCatalog = [];
  let profilesCatalog = [];
  const sparkSamples = [];

  // Mini-telemetria fixa e gráfico em tempo real na tela inicial
  async function pollHomeTelemetry() {
    try {
      const data = await api("/api/analytics");
      const k = data.kpis || {};
      const llama = data.realtime?.llama || {};
      const jobs = data.realtime?.active_jobs || [];
      document.getElementById("ft-prompts").textContent = fmtNum(k.total_generations);
      document.getElementById("ft-score").textContent = `${Number(k.avg_score || 0).toFixed(1)}/10`;
      document.getElementById("ft-tokens").textContent = fmtNum(k.tokens_total);
      document.getElementById("ft-top-ai").textContent = k.top_provider || "Llama.cpp";
      document.getElementById("ft-top-ai-sub").textContent = `${k.local_free_pct ?? 100}% uso local gratuito`;

      const sideStatus = document.getElementById("side-llama-status");
      if (sideStatus) {
        sideStatus.replaceChildren();
        sideStatus.append(el("span", llama.online ? "live-dot pulse" : "live-dot off"));
        sideStatus.append(
          document.createTextNode(
            llama.online ? `Llama.cpp · ${llama.model || "online"}` : "Llama.cpp offline"
          )
        );
      }

      const rtLabel = document.getElementById("ft-rt-label");
      if (llama.processing || jobs.length) {
        rtLabel.textContent = `Gerando agora: ${llama.decoded_tokens || 0} tok`;
      } else {
        rtLabel.textContent = llama.online ? `Motor pronto (${llama.model || "local"})` : "Motor offline";
      }

      // Usa série diária ou pulso ao vivo no mini-gráfico fixo
      const val = llama.processing
        ? Math.max(5, Number(llama.decoded_tokens || 0))
        : Number((data.recent_generations?.[0]?.tokens_total) || 0);
      sparkSamples.push({
        label: "",
        value: val,
        tip: `Tokens recentes / ativos: ${fmtNum(val)}`,
      });
      if (sparkSamples.length > 10) sparkSamples.shift();
      renderAreaChart(document.getElementById("ft-sparkline"), sparkSamples, {
        height: 54,
        minMax: 20,
        color: "#3574f2",
      });
    } catch {
      // Silencioso
    }
  }
  pollHomeTelemetry();
  setInterval(pollHomeTelemetry, 2500);

  function paintDetail() {
    const current = providers.find((item) => item.id === select.value);
    detail.textContent = current ? current.detail : "";
  }

  function paintModel() {
    const current = modelCatalog.find((item) => item.id === modelSelect.value);
    const prov = providers.find((item) => item.id === select.value);
    if (current && current.detail) {
      detail.textContent = `${prov ? prov.detail + " · " : ""}${current.detail}`;
    } else {
      paintDetail();
    }
  }

  function paintSkillInfo() {
    if (skillSelect.value === "auto") {
      skillDetail.textContent = "Detecta automaticamente a Skill ideal pelo título e contexto (+ Compliance se for área sensível).";
      return;
    }
    const found = skillsCatalog.find((s) => s.id === skillSelect.value);
    skillDetail.textContent = found ? found.summary : "";
  }

  function paintProfileInfo() {
    const found = profilesCatalog.find((p) => p.id === profileSelect.value);
    profileDetail.textContent = found ? found.summary : "";
  }

  async function loadSkills() {
    const data = await api("/api/skills");
    skillsCatalog = data.skills || [];
    profilesCatalog = data.target_profiles || [];

    for (const s of skillsCatalog) {
      const opt = document.createElement("option");
      opt.value = s.id;
      opt.textContent = `${s.emoji} ${s.name}`;
      skillSelect.append(opt);
    }

    profileSelect.replaceChildren();
    for (const p of profilesCatalog) {
      const opt = document.createElement("option");
      opt.value = p.id;
      opt.textContent = p.name;
      profileSelect.append(opt);
    }
    paintSkillInfo();
    paintProfileInfo();
  }

  async function loadModels(providerId) {
    modelSelect.replaceChildren();
    const data = await api(`/api/providers/${providerId}/models`);
    modelCatalog = data.models || [];
    if (!modelCatalog.length) {
      const option = document.createElement("option");
      option.value = "";
      option.textContent = "Nenhum modelo encontrado";
      modelSelect.append(option);
      return;
    }
    for (const item of modelCatalog) {
      const option = document.createElement("option");
      option.value = item.id;
      option.textContent = item.label || item.id;
      modelSelect.append(option);
    }
    if (data.selected) modelSelect.value = data.selected;
    paintModel();
  }

  async function runLiveDiagnosis() {
    const titulo = tituloInput.value.trim();
    const contexto = contextoInput.value.trim();
    const coachSkill = document.getElementById("coach-skill");
    const coachPct = document.getElementById("coach-pct");
    const coachBar = document.getElementById("coach-bar");
    const coachPillars = document.getElementById("coach-pillars");

    if (!titulo && !contexto) {
      coachSkill.textContent = "Skill ativa: aguardando sua ideia…";
      coachPct.textContent = "Clareza da entrada: 0%";
      coachBar.style.width = "0%";
      coachPillars.replaceChildren();
      return;
    }

    try {
      const diag = await api("/api/diagnose", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          titulo,
          contexto,
          tom: tomInput.value,
          skill_id: skillSelect.value,
        }),
      });
      coachSkill.textContent = `Skill ativa: ${diag.active_skill_name}${diag.regulated_domain ? " + ⚖️ Compliance" : ""}`;
      coachPct.textContent = `Clareza da entrada: ${diag.completeness_pct}%`;
      coachBar.style.width = `${diag.completeness_pct}%`;
      coachPillars.replaceChildren();
      for (const p of diag.present_pillars || []) {
        coachPillars.append(el("span", "pill ok", `✓ ${p}`));
      }
      for (const m of diag.missing_pillars || []) {
        const shortName = m.split("(")[0].trim();
        coachPillars.append(el("span", "pill warn", `+ ${shortName} (vira variável)`));
      }
      if (diag.regulated_domain) {
        coachPillars.append(el("span", "pill reg", "⚖️ Salvaguardas éticas/regulatórias ativadas"));
      }
    } catch {
      // Diagnóstico silencioso
    }
  }

  function scheduleDiagnosis() {
    clearTimeout(scheduleDiagnosis._t);
    scheduleDiagnosis._t = setTimeout(runLiveDiagnosis, 220);
  }

  [tituloInput, contextoInput, tomInput].forEach((node) => {
    node.addEventListener("input", scheduleDiagnosis);
  });
  skillSelect.addEventListener("change", () => {
    paintSkillInfo();
    runLiveDiagnosis();
  });
  profileSelect.addEventListener("change", paintProfileInfo);

  const sectorSelect = document.getElementById("sector-template");
  const sectorSearch = document.getElementById("sector-search");
  let sectorTemplates = [];
  function renderSectors() {
    const selected = sectorSelect.value;
    const q = sectorSearch.value.toLocaleLowerCase("pt-BR").normalize("NFD").replace(/[\u0300-\u036f]/g, "");
    sectorSelect.replaceChildren(el("option", null, "Selecione um segmento"));
    sectorSelect.firstChild.value = "";
    for (const sector of sectorTemplates) {
      const text = `${sector.label} ${sector.keywords.join(" ")} ${sector.objective}`.toLocaleLowerCase("pt-BR").normalize("NFD").replace(/[\u0300-\u036f]/g, "");
      if (text.includes(q)) { const option = el("option", null, sector.label); option.value = sector.id; sectorSelect.append(option); }
    }
    if (Array.from(sectorSelect.options).some((option) => option.value === selected)) sectorSelect.value = selected;
    if (sectorSelect.options.length === 1) sectorSelect.firstChild.textContent = "Nenhum exemplo encontrado — tente outra palavra";
  }
  api("/api/sectors").catch(() => api("/static/sectors.json")).then((items) => {
    sectorTemplates = items;
    renderSectors();
    sectorSelect.disabled = false;
  }).catch(() => {
    sectorSelect.firstChild.textContent = "Exemplos indisponíveis";
    document.getElementById("sector-description").textContent = "Não foi possível carregar os exemplos. Atualize a página para tentar novamente.";
  });
  sectorSearch.addEventListener("input", renderSectors);
  sectorSelect.addEventListener("change", () => {
    const tpl = sectorTemplates.find((x) => x.id === sectorSelect.value);
    if (!tpl) return;
    tituloInput.value = tpl.titulo;
    contextoInput.value = tpl.contexto;
    tomInput.value = tpl.tom;
    skillSelect.value = tpl.skill;
    profileSelect.value = tpl.profile;
    document.getElementById("sector-description").textContent = `${tpl.objective}. Entregável: ${tpl.output}.`;
    paintSkillInfo(); paintProfileInfo(); runLiveDiagnosis();
    toast("Segmento carregado. Personalize os dados do projeto.");
  });

  document.querySelectorAll("[data-tpl]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const tpl = STARTER_TEMPLATES[btn.dataset.tpl];
      if (!tpl) return;
      tituloInput.value = tpl.titulo;
      contextoInput.value = tpl.contexto;
      tomInput.value = tpl.tom;
      skillSelect.value = tpl.skill || "auto";
      if (tpl.profile) profileSelect.value = tpl.profile;
      paintSkillInfo();
      paintProfileInfo();
      runLiveDiagnosis();
      toast("Exemplo carregado — ajuste livremente!");
    });
  });

  document.getElementById("apply-helper").addEventListener("click", () => {
    const pub = document.getElementById("h-publico").value.trim();
    const obj = document.getElementById("h-objetivo").value.trim();
    const fmt = document.getElementById("h-formato").value.trim();
    const ev = document.getElementById("h-evitar").value.trim();
    const parts = [];
    if (pub) parts.push(`Público-alvo: ${pub}.`);
    if (obj) parts.push(`Objetivo principal: ${obj}.`);
    if (fmt) parts.push(`Formato / onde será usado: ${fmt}.`);
    if (ev) parts.push(`Restrições (o que evitar): ${ev}.`);
    if (!parts.length) {
      toast("Preencha pelo menos um campo do assistente");
      return;
    }
    const current = contextoInput.value.trim();
    contextoInput.value = current ? `${current}\n${parts.join("\n")}` : parts.join("\n");
    document.getElementById("context-helper").open = false;
    runLiveDiagnosis();
    toast("Contexto montado com sucesso!");
  });

  quickTestBtn.addEventListener("click", async () => {
    const providerId = select.value;
    quickTestBtn.disabled = true;
    const oldText = quickTestBtn.textContent;
    quickTestBtn.textContent = "Testando…";
    errorBox.hidden = true;
    try {
      const res = await api(`/api/providers/${providerId}/test`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ model: modelSelect.value }),
      });
      const secs = res.latency_ms ? ` em ${(res.latency_ms / 1000).toFixed(1)} s` : "";
      toast(`Modelo ${res.model} pronto${secs}!`);
      await loadModels(providerId);
    } catch (err) {
      errorBox.hidden = false;
      errorBox.textContent = err.message;
    } finally {
      quickTestBtn.disabled = false;
      quickTestBtn.textContent = oldText;
    }
  });

  Promise.all([loadSkills(), api("/api/providers")])
    .then(async ([, data]) => {
      providers = data.providers;
      for (const item of providers) {
        const option = document.createElement("option");
        option.value = item.id;
        option.textContent = item.id === "llama" ? `${item.name} (Padrão · Local Gratuito)` : item.name;
        select.appendChild(option);
      }
      const preferred = providers.find((item) => item.id === data.default_provider && item.available)
        || providers.find((item) => item.id === "llama" && item.available)
        || providers.find((item) => item.available)
        || providers.find((item) => item.id === "llama")
        || providers[0];
      if (preferred) select.value = preferred.id;
      paintDetail();
      await loadModels(select.value);
    })
    .catch((err) => {
      errorBox.hidden = false;
      errorBox.textContent = err.message;
    });

  select.addEventListener("change", () => {
    paintDetail();
    loadModels(select.value).catch((err) => {
      errorBox.hidden = false;
      errorBox.textContent = err.message;
    });
  });
  modelSelect.addEventListener("change", paintModel);

  document.getElementById("form").addEventListener("submit", async (event) => {
    event.preventDefault();
    errorBox.hidden = true;
    const button = event.target.querySelector("button[type=submit]");
    button.disabled = true;
    const oldLabel = button.textContent;
    button.textContent = "Iniciando motor de regras…";
    const segmentos = document.getElementById("segmentos").value;
    const customRules = document.getElementById("custom_rules").value.trim();
    const body = {
      titulo: tituloInput.value,
      contexto: contextoInput.value,
      idioma: document.getElementById("idioma").value,
      tom: tomInput.value,
      provider_id: select.value,
      model: modelSelect.value,
      skill_id: skillSelect.value,
      target_profile: profileSelect.value,
    };
    if (segmentos) body.segmentos_esperados = Number(segmentos);
    if (customRules) body.custom_rules = customRules;
    try {
      const created = await api("/api/generate", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(body),
      });
      location.href = `/g/${created.id}`;
    } catch (err) {
      errorBox.hidden = false;
      errorBox.textContent = err.message;
      button.disabled = false;
      button.textContent = oldLabel;
    }
  });
}

/* ============================================================================
   PÁGINA: HISTÓRICO (/historico)
   ============================================================================ */
if (page === "history") {
  const list = document.getElementById("list");
  const search = document.getElementById("q");
  const pageSize = 10;
  let currentPage = 1;
  let requestId = 0;
  const pagination = el("nav", "row");
  pagination.setAttribute("aria-label", "Paginação do histórico");
  pagination.style.marginTop = "16px";
  const previous = el("button", "ghost", "Anterior");
  const pageInfo = el("span", "meta");
  pageInfo.setAttribute("aria-live", "polite");
  const next = el("button", "ghost", "Próxima");
  previous.type = next.type = "button";
  pagination.append(previous, pageInfo, next);
  pagination.hidden = true;
  list.after(pagination);
  previous.addEventListener("click", () => {
    if (currentPage > 1) { currentPage--; load(); }
  });
  next.addEventListener("click", () => { currentPage++; load(); });
  const urlQ = new URLSearchParams(location.search).get("q");
  if (urlQ) search.value = urlQ;

  async function load() {
    const id = ++requestId;
    previous.disabled = next.disabled = true;
    list.replaceChildren(el("div", "skel"));
    const q = encodeURIComponent(search.value.trim());
    try {
      // One extra record tells us whether another page exists.
      const data = await api(`/api/generations?limit=${pageSize + 1}&offset=${(currentPage - 1) * pageSize}&q=${q}`);
      if (id !== requestId) return;
      if (!data.items.length && currentPage > 1) {
        currentPage--;
        return load();
      }
      pagination.hidden = !data.items.length;
      previous.disabled = currentPage === 1;
      next.disabled = data.items.length <= pageSize;
      pageInfo.textContent = `Página ${currentPage}`;
      list.replaceChildren();
      if (!data.items.length) {
        const empty = el("div", "empty");
        empty.append(el("p", null, "Nenhum projeto encontrado."));
        const link = el("a", "primary", "+ Criar Novo Prompt");
        link.href = "/";
        empty.append(link);
        list.append(empty);
        return;
      }
      for (const item of data.items.slice(0, pageSize)) {
        const card = el("a", "card");
        card.href = `/g/${item.id}`;
        const head = el("div", "row");
        head.style.justifyContent = "space-between";
        head.append(el("h2", null, item.titulo));
        const labels = {
          pending: "na fila",
          processing: "gerando",
          paused: "pausada",
          cancelled: "interrompida",
          done: "pronta",
          failed: "falhou",
        };
        head.append(el("span", `status ${item.status}`, labels[item.status] || item.status));
        card.append(head);
        const score = item.score_qualidade == null ? "sem nota" : `${item.score_qualidade}/10`;
        card.append(el("p", "meta", `${item.provider_id} · Nota ${score} · ${new Date(item.created_at).toLocaleString("pt-BR")}`));
        list.append(card);
      }
    } catch (err) {
      if (id !== requestId) return;
      pagination.hidden = true;
      list.replaceChildren(el("div", "banner bad", err.message));
    }
  }

  search.addEventListener("input", () => {
    clearTimeout(search._t);
    requestId++;
    currentPage = 1;
    pagination.hidden = true;
    search._t = setTimeout(load, 250);
  });
  load();
}

/* ============================================================================
   PÁGINA: CONFIGURAÇÕES (/configuracoes)
   ============================================================================ */
if (page === "settings") {
  const form = document.getElementById("settings");
  const message = document.getElementById("settings-msg");

  function show(kind, text) {
    message.hidden = false;
    message.className = `banner ${kind}`;
    message.textContent = text;
  }

  api("/api/settings").then((data) => {
    document.getElementById("default_provider").value = data.default_provider || "llama";
    document.getElementById("llama_base_url").value = data.llama_base_url || "http://127.0.0.1:8081/v1";
    document.getElementById("llama_model").value = data.llama_model || "";
    document.getElementById("custom_rules").value = data.custom_rules || "";
    document.getElementById("strict_rules").checked = data.strict_rules !== false;
    document.getElementById("deepseek-hint").textContent = data.deepseek.configured
      ? `Chave salva, termina em ${data.deepseek.hint}`
      : "Nenhuma chave salva (opcional)";
    document.getElementById("gemini-hint").textContent = data.gemini.configured
      ? `Chave salva, termina em ${data.gemini.hint}`
      : "Nenhuma chave salva (opcional)";
  }).catch((err) => show("bad", err.message));

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const body = {
      default_provider: document.getElementById("default_provider").value,
      llama_base_url: document.getElementById("llama_base_url").value,
      llama_model: document.getElementById("llama_model").value,
      custom_rules: document.getElementById("custom_rules").value,
      strict_rules: document.getElementById("strict_rules").checked,
      clear_deepseek: document.getElementById("clear_deepseek").checked,
      clear_gemini: document.getElementById("clear_gemini").checked,
    };
    const deepseek = document.getElementById("deepseek_api_key").value.trim();
    const gemini = document.getElementById("gemini_api_key").value.trim();
    if (deepseek) body.deepseek_api_key = deepseek;
    if (gemini) body.gemini_api_key = gemini;
    try {
      await api("/api/settings", {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(body),
      });
      document.getElementById("deepseek_api_key").value = "";
      document.getElementById("gemini_api_key").value = "";
      document.getElementById("clear_deepseek").checked = false;
      document.getElementById("clear_gemini").checked = false;
      show("ok", "Configurações e regras globais salvas com sucesso.");
      toast("Salvo");
    } catch (err) {
      show("bad", err.message);
    }
  });

  form.querySelectorAll("[data-test]").forEach((button) => {
    button.addEventListener("click", async () => {
      const id = button.dataset.test;
      button.disabled = true;
      const body = {};
      if (id === "deepseek") body.api_key = document.getElementById("deepseek_api_key").value;
      if (id === "gemini") body.api_key = document.getElementById("gemini_api_key").value;
      if (id === "llama") {
        body.base_url = document.getElementById("llama_base_url").value;
        body.model = document.getElementById("llama_model").value;
      }
      try {
        const result = await api(`/api/providers/${id}/test`, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(body),
        });
        const lat = result.latency_ms ? ` em ${(result.latency_ms / 1000).toFixed(1)} s (modelo liberado)` : "";
        show("ok", result.ok ? `Conexão ok com ${result.model}${lat}.` : `Resposta inesperada de ${result.model}.`);
      } catch (err) {
        show("bad", err.message);
      } finally {
        button.disabled = false;
      }
    });
  });
}

/* ============================================================================
   PÁGINA: RESULTADO & AUDITORIA (/g/:id)
   ============================================================================ */
if (page === "result") {
  const root = document.getElementById("result");
  const modal = document.getElementById("modal");
  const id = location.pathname.split("/").filter(Boolean).pop();
  let timer = null;
  const liveProgressSamples = [];

  function steps(phase, status) {
    const names = [
      "1. Arquitetura & Regras",
      "2. Construção Markdown",
      "3. Auditoria & Auto-Cura",
    ];
    const order = { analisando: 0, gerando: 1, auditando: 2 };
    const current = status === "done" ? 3 : (order[phase] ?? 0);
    const list = el("ol", "steps");
    names.forEach((name, index) => {
      const item = el("li", index < current ? "done" : index === current ? "on" : "", name);
      list.append(item);
    });
    return list;
  }

  function openPrompt(segment) {
    modal.hidden = false;
    modal.replaceChildren();
    const dialog = el("div", "dialog");
    dialog.append(el("h3", null, `${segment.emoji} ${segment.nome}`));

    const rawTemplate = segment.prompt_md || "";
    const vars = extractVariablesJs(rawTemplate);
    const values = {};

    const pre = el("pre", "prompt", rawTemplate);

    function rebuildPreview() {
      let current = rawTemplate;
      for (const v of vars) {
        const typed = (values[v] || "").trim();
        if (typed) {
          current = current.split(`[${v}]`).join(typed);
        }
      }
      pre.textContent = current;
      return current;
    }

    if (vars.length) {
      const varsPanel = el("div", "vars-panel");
      varsPanel.append(
        el(
          "strong",
          null,
          `Personalizar ${vars.length} variável(is) antes de copiar (opcional):`
        )
      );
      const grid = el("div", "vars-grid");
      for (const v of vars) {
        const wrap = el("div");
        const parts = v.split(":");
        const labelName = parts[0].trim();
        const hintText = parts.slice(1).join(":").trim();
        wrap.append(el("label", null, labelName));
        const inp = document.createElement("input");
        inp.placeholder = hintText || `Valor para ${labelName}`;
        inp.addEventListener("input", () => {
          values[v] = inp.value;
          rebuildPreview();
        });
        wrap.append(inp);
        grid.append(wrap);
      }
      varsPanel.append(grid);
      dialog.append(varsPanel);
    }

    dialog.append(pre);
    const row = el("div", "row");
    row.style.marginTop = "14px";
    const close = el("button", "ghost", "Fechar");
    close.addEventListener("click", () => { modal.hidden = true; });
    const copy = el("button", "primary", "Copiar Prompt Pronto");
    copy.addEventListener("click", () => copyText(rebuildPreview(), "Prompt copiado!"));
    row.append(close, copy);
    if (vars.length) {
      const copyRaw = el("button", "ghost", "Copiar com [colchetes]");
      copyRaw.addEventListener("click", () => copyText(rawTemplate, "Template original copiado!"));
      row.append(copyRaw);
    }
    dialog.append(row);
    modal.append(dialog);
  }

  function openRefine(segment, prefill = "") {
    modal.hidden = false;
    modal.replaceChildren();
    const dialog = el("div", "dialog");
    dialog.append(el("h3", null, `Refinar: ${segment.nome}`));
    dialog.append(el("p", "meta", "Descreva o ajuste desejado. O motor reavalia as 12 regras após aplicar."));
    const area = document.createElement("textarea");
    area.placeholder = "Ex.: Deixe o tom mais técnico, adicione exemplos numéricos reais e endureça os critérios de qualidade.";
    area.value = prefill;
    dialog.append(area);
    const note = el("div", "banner");
    note.hidden = true;
    dialog.append(note);
    const row = el("div", "actions");
    const cancel = el("button", "ghost", "Cancelar");
    cancel.addEventListener("click", () => { modal.hidden = true; });
    const go = el("button", "primary", "Aplicar Refinamento");
    go.addEventListener("click", async () => {
      go.disabled = true;
      note.hidden = true;
      try {
        const result = await api(`/api/generations/${id}/refine`, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ segment_id: segment.id, instruction: area.value }),
        });
        const lines = [];
        if (result.interpretacao) lines.push(result.interpretacao);
        if (result.score != null) lines.push(`Nova nota: ${result.score}/10.`);
        if (result.conflitos?.length) lines.push(`Conflitos: ${result.conflitos.join(" ")}`);
        if (result.changelog?.length) lines.push(result.changelog.join(" · "));
        note.hidden = false;
        note.className = "banner ok";
        note.textContent = lines.join(" ");
        toast("Segmento refinado e reauditado");
        setTimeout(() => { modal.hidden = true; load(); }, 950);
      } catch (err) {
        note.hidden = false;
        note.className = "banner bad";
        note.textContent = err.message;
        go.disabled = false;
      }
    });
    row.append(cancel, go);
    dialog.append(row);
    modal.append(dialog);
  }

  async function sendFeedback(segmentId, value, button) {
    await api(`/api/segments/${segmentId}/feedback`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ feedback: value }),
    });
    button.parentElement.querySelectorAll("[data-vote]").forEach((node) => node.classList.remove("primary"));
    button.classList.add("primary");
    toast("Feedback registrado");
  }

  function jobControls(status) {
    const row = el("div", "row");
    const act = async (action, button) => {
      button.disabled = true;
      try {
        await api(`/api/generations/${id}/${action}`, { method: "POST" });
        load();
      } catch (err) {
        toast(err.message);
        button.disabled = false;
      }
    };
    if (status === "paused") {
      const resume = el("button", "primary", "Retomar");
      resume.addEventListener("click", () => act("resume", resume));
      row.append(resume);
    } else {
      const pause = el("button", "ghost", "Pausar");
      pause.addEventListener("click", () => act("pause", pause));
      row.append(pause);
    }
    const stop = el("button", "stop", "Parar");
    stop.addEventListener("click", () => act("stop", stop));
    row.append(stop);
    return row;
  }

  function buildFullPackageText(data) {
    const lines = [
      `# PACOTE DE PROMPTS SGP-X — ${data.titulo}`,
      `Ordem recomendada: ${data.ordem_uso || ""}`,
      "",
    ];
    for (const seg of data.segmentos || []) {
      lines.push(`====================================================================`);
      lines.push(`SEGMENTO ${seg.ordem}: ${seg.emoji} ${seg.nome} (${seg.score ?? "-"}/10)`);
      if (seg.justificativa) lines.push(`Escopo: ${seg.justificativa}`);
      lines.push(`====================================================================\n`);
      lines.push(seg.prompt_md || "");
      lines.push("\n");
    }
    return lines.join("\n");
  }

  function renderDimensions(detail) {
    const scores = detail?.scores;
    if (!scores) return null;
    const labels = [
      ["Especificidade", scores.especificidade],
      ["Completude", scores.completude],
      ["Acionabilidade", scores.acionabilidade],
      ["Sem Redundância", scores.redundancia],
      ["Independência", scores.independencia],
      ["Verificabilidade", scores.verificabilidade],
    ];
    const grid = el("div", "dim-grid");
    for (const [label, val] of labels) {
      if (val == null) continue;
      const item = el("div", "dim-item");
      item.append(el("span", "meta", label));
      item.append(el("strong", "score", `${val}/10`));
      grid.append(item);
    }
    return grid;
  }

  function renderXray(segment) {
    const detail = segment.score_detail;
    if (!detail) return null;
    const details = document.createElement("details");
    details.className = "xray";
    const rulesCount = detail.regras_aprovadas?.length || 0;
    const issuesCount = detail.pontos_fracos?.length || 0;
    const summary = document.createElement("summary");
    summary.style.cursor = "pointer";
    summary.textContent = `Raio-X de Regras & Qualidade (${rulesCount} regras aprovadas${issuesCount ? ` · ${issuesCount} ponto(s) de melhoria` : ""})`;
    details.append(summary);

    const dims = renderDimensions(detail);
    if (dims) details.append(dims);

    if (detail.regras_aprovadas?.length) {
      details.append(el("strong", null, "Regras determinísticas validadas:"));
      const ul = document.createElement("ul");
      for (const r of detail.regras_aprovadas) ul.append(el("li", null, `✓ ${r}`));
      details.append(ul);
    }

    if (detail.pontos_fortes?.length) {
      details.append(el("strong", null, "Pontos fortes:"));
      const ul = document.createElement("ul");
      for (const f of detail.pontos_fortes) ul.append(el("li", null, f));
      details.append(ul);
    }

    if (detail.sugestoes_melhoria?.length) {
      details.append(el("strong", null, "Sugestões de evolução:"));
      const ul = document.createElement("ul");
      for (const s of detail.sugestoes_melhoria) ul.append(el("li", null, s));
      details.append(ul);

      const autoFixBtn = el("button", "tiny primary", "✨ Aplicar essas melhorias automaticamente");
      autoFixBtn.addEventListener("click", () => {
        const prefill = "Aplique estas melhorias da auditoria mantendo todo o conteúdo forte:\n- "
          + detail.sugestoes_melhoria.slice(0, 4).join("\n- ");
        openRefine(segment, prefill);
      });
      details.append(autoFixBtn);
    }

    return details;
  }

  function render(data) {
    root.replaceChildren();
    const topPanel = el("div", "panel");
    topPanel.style.marginBottom = "16px";
    topPanel.append(el("h1", null, data.titulo));
    topPanel.firstChild.style.margin = "0 0 6px";
    topPanel.firstChild.style.fontSize = "24px";

    const meta = el("p", "meta");
    const model = data.model_used || data.requested_model;
    const tokInfo = data.tokens_output ? ` · ${fmtNum(data.tokens_input + data.tokens_output)} tokens (${fmtNum(data.tokens_input)} in / ${fmtNum(data.tokens_output)} out)` : "";
    meta.textContent = `Provedor: ${data.provider_id}${model ? " · Modelo: " + model : ""} · Idioma: ${data.idioma}${tokInfo}`;
    topPanel.append(meta);

    if (data.status === "pending" || data.status === "processing" || data.status === "paused") {
      topPanel.append(steps(data.phase, data.status));
      const note = data.progress
        || (data.status === "paused"
          ? "Pausada. Os segmentos concluídos estão salvos; retome para continuar."
          : "Construindo prompts segmento por segmento para máxima densidade…");
      topPanel.append(el("p", "meta", note));

      // Extrai contagem de tokens em tempo real do texto de progresso para plotar evolução ao vivo
      const tokMatch = /(\d+)\s*tokens/i.exec(note);
      const parsedTok = tokMatch ? Number(tokMatch[1]) : (liveProgressSamples.at(-1)?.value || 0);
      const stamp = new Date().toLocaleTimeString("pt-BR", { minute: "2-digit", second: "2-digit" });
      liveProgressSamples.push({ label: stamp, value: parsedTok, tip: `${stamp}: ${note}` });
      if (liveProgressSamples.length > 14) liveProgressSamples.shift();

      const liveChartBox = el("div");
      liveChartBox.style.margin = "14px 0";
      topPanel.append(liveChartBox);
      renderAreaChart(liveChartBox, liveProgressSamples, { height: 130, minMax: 60, color: "#059669" });

      topPanel.append(jobControls(data.status));
      root.append(topPanel);
      return;
    }

    if (data.status === "failed" || data.status === "cancelled") {
      const banner = el("div", "banner bad", data.error || "A geração falhou.");
      topPanel.append(banner);
      const retry = el("button", "primary", "Tentar Novamente");
      retry.addEventListener("click", async () => {
        retry.disabled = true;
        try {
          await api(`/api/generations/${id}/retry`, { method: "POST" });
          load();
        } catch (err) {
          banner.textContent = err.message;
          retry.disabled = false;
        }
      });
      topPanel.append(retry);
      root.append(topPanel);
      return;
    }

    const headBar = el("div", "row");
    headBar.style.justifyContent = "space-between";
    headBar.style.marginTop = "12px";
    const score = data.score_qualidade == null ? "sem nota" : `${data.score_qualidade}/10`;
    const approved = (data.score_qualidade || 0) >= 7;
    headBar.append(el("span", "score", `Score geral de qualidade: ${score} ${approved ? "· Aprovado nas 12 regras SGP-X" : ""}`));
    const copyAllBtn = el("button", "ghost tiny", "Copiar Pacote Completo");
    copyAllBtn.addEventListener("click", () => copyText(buildFullPackageText(data), "Pacote completo copiado!"));
    headBar.append(copyAllBtn);
    topPanel.append(headBar);

    if (data.rules_report) {
      const rr = data.rules_report;
      if (rr.needs_review) root.append(el("div", "banner bad", "Geração concluída com pendências: um ou mais segmentos não atingiram os critérios de aprovação. Revise o Raio-X e refine os segmentos sinalizados."));
      if (rr.semantic_audit_complete === false) root.append(el("div", "banner", "Auditoria semântica incompleta. Os segmentos indicados foram avaliados somente pelo motor determinístico."));
      const pills = el("div", "pillars");
      pills.style.marginTop = "12px";
      if (rr.active_skill_name) {
        pills.append(el("span", "pill ok", `Skill: ${rr.active_skill_name}`));
      }
      if (rr.target_profile) {
        pills.append(el("span", "pill", `Modo: ${rr.target_profile}`));
      }
      if (rr.regulated_domain) {
        pills.append(el("span", "pill reg", "⚖️ Compliance ativo"));
      }
      if (rr.healed_segments_count > 0) {
        pills.append(el("span", "pill warn", `✨ Auto-cura aplicada em ${rr.healed_segments_count} segmento(s)`));
      }
      topPanel.append(pills);
    }
    root.append(topPanel);

    const summary = el("section", "panel");
    summary.append(el("h2", "sec-title", "Resumo da Análise & Premissas Assumidas"));
    summary.append(el("p", null, data.resumo_analise || ""));
    root.append(summary);

    const cards = el("div", "cards");
    cards.style.marginTop = "16px";
    for (const segment of data.segmentos || []) {
      const card = el("article", "card");
      const head = el("div", "row");
      head.style.justifyContent = "space-between";
      head.append(el("h3", null, `${segment.emoji} ${segment.nome}`));
      head.append(el("span", "score", segment.score == null ? "" : `${segment.score}/10`));
      card.append(head);
      card.append(el("p", "meta", segment.justificativa || ""));

      const vars = extractVariablesJs(segment.prompt_md || "");
      if (vars.length) {
        card.append(
          el("p", "hint", `🔧 Contém ${vars.length} variável(is) personalizável(is) ao abrir o prompt.`)
        );
      }

      const row = el("div", "row");
      const view = el("button", "tiny primary", vars.length ? "Ver & Preencher Variáveis" : "Ver Prompt");
      view.addEventListener("click", () => openPrompt(segment));
      const copy = el("button", "tiny", "Copiar Direto");
      copy.addEventListener("click", () => copyText(segment.prompt_md));
      const refine = el("button", "tiny", "Refinar");
      refine.addEventListener("click", () => openRefine(segment));
      const up = el("button", "tiny", "👍 Útil");
      up.dataset.vote = "1";
      up.addEventListener("click", () => sendFeedback(segment.id, 1, up).catch((err) => toast(err.message)));
      const down = el("button", "tiny", "👎 Fraco");
      down.dataset.vote = "-1";
      down.addEventListener("click", () => sendFeedback(segment.id, -1, down).catch((err) => toast(err.message)));
      if (segment.feedback === 1) up.classList.add("primary");
      if (segment.feedback === -1) down.classList.add("primary");
      row.append(view, copy, refine, up, down);
      card.append(row);

      const xray = renderXray(segment);
      if (xray) card.append(xray);

      cards.append(card);
    }
    root.append(cards);

    const order = el("section", "panel");
    order.style.marginTop = "16px";
    order.append(el("h2", "sec-title", "Ordem Recomendada de Uso & Exportação"));
    order.append(el("p", null, data.ordem_uso || ""));
    if (data.checkpoint) order.append(el("p", "meta", data.checkpoint));
    const exports = el("div", "row");
    for (const format of ["md", "json", "pdf"]) {
      const link = el("a", "ghost", `Exportar ${format.toUpperCase()}`);
      link.href = `/api/generations/${id}/export?format=${format}`;
      exports.append(link);
    }
    const kitLink = el("a", "primary", "🏛️ Baixar Kit Enterprise Architect (.ZIP)");
    kitLink.href = `/api/generations/${id}/export?format=kit`;
    exports.append(kitLink);
    order.append(exports);
    root.append(order);
  }

  async function load() {
    clearTimeout(timer);
    try {
      const data = await api(`/api/generations/${id}`);
      render(data);
      if (data.status === "pending" || data.status === "processing" || data.status === "paused") {
        timer = setTimeout(load, 2000);
      }
    } catch (err) {
      root.replaceChildren(el("div", "banner bad", err.message));
    }
  }

  modal.addEventListener("click", (event) => {
    if (event.target === modal) modal.hidden = true;
  });
  load();
}
