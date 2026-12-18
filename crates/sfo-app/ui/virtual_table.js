// Komponen tabel tervirtualisasi untuk mendukung 100.000+ baris preview secara responsif (T5.1, T5.8).

export class VirtualPreviewTable {
  constructor({ viewport, spacer, rowsContainer, rowHeight = 34, fetchSlice, onToggle, getBadgeText }) {
    this.viewport = viewport;
    this.spacer = spacer;
    this.rowsContainer = rowsContainer;
    this.rowHeight = rowHeight;
    this.fetchSlice = fetchSlice;
    this.onToggle = onToggle;
    this.getBadgeText = getBadgeText;
    this.total = 0;
    this.pendingTimer = null;

    this.viewport.addEventListener("scroll", () => {
      if (this.pendingTimer) return;
      this.pendingTimer = requestAnimationFrame(() => {
        this.pendingTimer = null;
        this.render();
      });
    });
  }

  setTotal(total) {
    this.total = total;
    this.spacer.style.height = `${total * this.rowHeight}px`;
    this.viewport.scrollTop = 0;
    this.render();
  }

  async render() {
    if (this.total === 0) {
      this.rowsContainer.innerHTML = "";
      return;
    }

    const scrollTop = this.viewport.scrollTop;
    const viewHeight = this.viewport.clientHeight || 360;
    const buffer = 10;
    const start = Math.max(0, Math.floor(scrollTop / this.rowHeight) - buffer);
    const visibleCount = Math.ceil(viewHeight / this.rowHeight) + buffer * 2;
    const slice = await this.fetchSlice(start, visibleCount);
    if (!slice) return;

    this.total = slice.total;
    this.spacer.style.height = `${slice.total * this.rowHeight}px`;
    this.rowsContainer.style.transform = `translateY(${slice.offset * this.rowHeight}px)`;

    const fragment = document.createDocumentFragment();
    for (const row of slice.rows) {
      const div = document.createElement("div");
      div.className = `preview-row${row.skip_reason ? " is-skipped" : ""}`;

      const cb = document.createElement("input");
      cb.type = "checkbox";
      cb.checked = row.selected;
      cb.disabled = Boolean(row.skip_reason);
      cb.addEventListener("change", () => this.onToggle(row.index, cb.checked));

      const fromSpan = document.createElement("span");
      fromSpan.className = "ellipsis";
      fromSpan.title = row.from;
      fromSpan.textContent = row.from;

      const arrow = document.createElement("span");
      arrow.textContent = "→";

      const toSpan = document.createElement("span");
      toSpan.className = "ellipsis";
      toSpan.title = row.to;
      toSpan.textContent = row.to;

      const badgeWrap = document.createElement("span");
      const badgeText = this.getBadgeText(row);
      if (badgeText) {
        const badge = document.createElement("span");
        badge.className = `badge ${row.skip_reason ? "badge-muted" : "badge-warn"}`;
        badge.textContent = badgeText;
        badgeWrap.appendChild(badge);
      }

      div.append(cb, fromSpan, arrow, toSpan, badgeWrap);
      fragment.appendChild(div);
    }

    this.rowsContainer.replaceChildren(fragment);
  }
}
