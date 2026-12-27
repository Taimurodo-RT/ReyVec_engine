// Работает внутри страницы книги: схемы Mermaid → обложка → оглавление → Paged.js.
// Когда всё разложено по страницам, ставит window.__knigaGotova = true (его ждёт sobrat.mjs).
(async () => {
  const log = (s) => console.log("КНИГА: " + s);

  // 1. Схемы. Pandoc отдаёт ```mermaid как <pre class="mermaid"><code>…</code></pre>.
  mermaid.initialize({
    startOnLoad: false,
    theme: "base",
    fontFamily: "Inter, sans-serif",
    flowchart: { htmlLabels: true, curve: "basis", useMaxWidth: true },
    themeVariables: {
      primaryColor: "#eef3fb",
      primaryBorderColor: "#3d6bb3",
      primaryTextColor: "#1b2230",
      lineColor: "#5a6478",
      clusterBkg: "#f7f8fb",
      clusterBorder: "#c4cad6",
      fontSize: "14px",
    },
  });
  const blocks = [...document.querySelectorAll("pre.mermaid")];
  let n = 0;
  for (const pre of blocks) {
    const src = pre.textContent;
    const box = document.createElement("div");
    box.className = "shema";
    pre.replaceWith(box);
    try {
      const { svg } = await mermaid.render("shema" + n++, src);
      box.innerHTML = svg;
    } catch (e) {
      const fail = box.closest(".glava-fail")?.dataset.fail ?? "?";
      log(`ОШИБКА схемы в ${fail}: ${String(e.message || e).split("\n")[0]}`);
      box.textContent = "[схема не нарисовалась]";
    }
  }

  // Pandoc вешает id и классы на <section>; заголовку нужны свои (для оглавления и CSS).
  let hn = 0;
  for (const h of document.querySelectorAll("h1, h2")) {
    const sec = h.parentElement;
    if (sec.tagName === "SECTION") for (const c of sec.classList) if (!c.startsWith("level")) h.classList.add(c);
    if (!h.id) h.id = "zag" + hn++;
  }

  // Номера глав ставятся здесь, по порядку: в файлах глав их нет, поэтому новая глава
  // в середине книги не требует перенумеровывать остальные.
  let glava = 0;
  for (const h of document.querySelectorAll("h1")) {
    if (h.classList.contains("chast") || h.closest(".bez-oglavleniya") || h.classList.contains("bez-oglavleniya")) continue;
    h.textContent = `${++glava}. ${h.textContent}`;
  }

  // 2. Оглавление: части (h1.chast), главы (h1) и разделы (h2) глав.
  const toc = document.querySelector("#oglavlenie-spisok");
  if (toc) {
    for (const h of document.querySelectorAll("h1, h2")) {
      if (h.closest(".bez-oglavleniya") || h.classList.contains("bez-oglavleniya") || !h.id) continue;
      const kind = h.tagName === "H1" ? (h.classList.contains("chast") ? "chast" : "glava") : "razdel";
      if (kind === "razdel" && h.closest("section.level1")?.classList.contains("bez-razdelov")) continue;
      const li = document.createElement("li");
      li.className = "ogl-" + kind;
      const a = document.createElement("a");
      a.href = "#" + h.id;
      a.textContent = h.textContent;
      li.appendChild(a);
      toc.appendChild(li);
    }
  }

  // 3. Колонтитул: имя текущей главы.
  for (const h of document.querySelectorAll("h1")) {
    h.dataset.titul = h.textContent;
  }

  // 4. Картинки должны загрузиться до раскладки, иначе Paged.js не знает их высоту.
  await Promise.all(
    [...document.images].map((img) =>
      img.complete
        ? null
        : new Promise((ok) => {
            img.onload = ok;
            img.onerror = () => {
              log("ОШИБКА картинки: " + img.getAttribute("src"));
              ok();
            };
          }),
    ),
  );
  for (const img of document.images) {
    if (img.naturalWidth === 0) log("ОШИБКА картинки: " + img.getAttribute("src"));
  }

  await PagedPolyfill.preview();
  window.__knigaGotova = true;
})().catch((e) => {
  console.error("КНИГА: ОШИБКА сборки: " + e);
  window.__knigaGotova = true;
});
