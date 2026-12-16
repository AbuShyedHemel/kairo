// SPDX-License-Identifier: GPL-3.0-or-later

import Cairo from 'cairo';
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GObject from 'gi://GObject';
import Meta from 'gi://Meta';
import Pango from 'gi://Pango';
import Shell from 'gi://Shell';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';
import * as PopupMenu from 'resource:///org/gnome/shell/ui/popupMenu.js';
import { Extension } from 'resource:///org/gnome/shell/extensions/extension.js';

const KAIRO_BUS = 'io.github.abushyedhemel.Kairo.Daemon';
const KAIRO_PATH = '/io/github/abushyedhemel/Kairo/Daemon';

const KAIRO_IFACE = `
<node>
  <interface name="io.github.abushyedhemel.Kairo.Daemon">
    <method name="GetSnapshotJson">
      <arg type="s" direction="out" name="json"/>
    </method>
    <method name="GetConfigJson">
      <arg type="s" direction="out" name="json"/>
    </method>
    <method name="GetClipboardHistory">
      <arg type="s" direction="in" name="query"/>
      <arg type="b" direction="in" name="regex"/>
      <arg type="u" direction="in" name="limit"/>
      <arg type="s" direction="out" name="json"/>
    </method>
    <method name="SelectClipboardItem">
      <arg type="x" direction="in" name="id"/>
      <arg type="b" direction="in" name="plain"/>
      <arg type="b" direction="out" name="ok"/>
    </method>
    <method name="PushClipboardText">
      <arg type="s" direction="in" name="text"/>
      <arg type="s" direction="in" name="source_app"/>
      <arg type="b" direction="out" name="ok"/>
    </method>
    <method name="SetClipboardPrivate">
      <arg type="b" direction="in" name="private_mode"/>
      <arg type="b" direction="out" name="ok"/>
    </method>
    <method name="ToggleKeepAwake">
      <arg type="u" direction="in" name="minutes"/>
      <arg type="s" direction="out" name="json"/>
    </method>
    <method name="ToggleMicMute">
      <arg type="b" direction="out" name="muted"/>
    </method>
    <method name="Quit">
      <arg type="b" direction="out" name="ok"/>
    </method>
    <method name="OpenPanel">
      <arg type="s" direction="in" name="tab"/>
      <arg type="b" direction="out" name="ok"/>
    </method>
    <signal name="SnapshotUpdated">
      <arg type="s" name="json"/>
    </signal>
    <signal name="FeaturesChanged"/>
  </interface>
</node>`;

const KairoProxy = Gio.DBusProxy.makeProxyWrapper(KAIRO_IFACE);

/** Samples kept for the network chart (one per snapshot, about a minute). */
const NET_HISTORY = 60;

/** Chart colours, [r, g, b] in 0–1. */
const COLORS = {
    cpu: [0.38, 0.65, 0.98],
    memory: [0.65, 0.55, 0.98],
    temperature: [0.98, 0.57, 0.24],
    disk: [0.20, 0.83, 0.60],
    down: [0.22, 0.74, 0.97],
    up: [0.96, 0.45, 0.71],
    battery: [0.29, 0.87, 0.50],
    ai: [0.75, 0.52, 0.99],
    weekly: [0.38, 0.65, 0.98],
    warn: [0.98, 0.75, 0.14],
    crit: [0.97, 0.44, 0.44],
};

/**
 * Items drawn as two compact rows beside one icon. The values for each row come
 * from `rows(snap, config)` as [{ text, level }] where level is '', 'warn' or 'crit'.
 */
const STACKED = {
    'ai-limits': {
        tags: [['5h', ''], ['Wk', '']],
        rows: (snap) => [snap.ai_usage?.five_hour_pct, snap.ai_usage?.seven_day_pct].map((pct) => ({
            text: pct == null ? null : `${Math.round(pct)}%`,
            level: pct >= 90 ? 'crit' : pct >= 75 ? 'warn' : '',
        })),
    },
    // Download and upload share one item when both are on: download on top.
    'network': {
        tags: [['↓', 'kairo-pill-stack-tag-down'], ['↑', 'kairo-pill-stack-tag-up']],
        valueClass: 'kairo-pill-stack-rate',
        rows: (snap, cfg) => {
            const unit = cfg?.monitor?.network_unit ?? 'bytes-per-sec';
            return [snap.network?.rx_bytes_per_sec, snap.network?.tx_bytes_per_sec].map((v) => ({
                text: v == null ? null : formatRateCompact(v, unit),
                level: '',
            }));
        },
    },
};

const TABS = [
    ['system', 'System'],
    ['ai', 'AI'],
    ['clipboard', 'Clipboard'],
    ['controls', 'Controls'],
];

function formatRate(bytesPerSec, unitMode) {
    const isBits = unitMode === 'bits-per-sec';
    const val = Math.max(0, isBits ? bytesPerSec * 8 : bytesPerSec);
    const units = isBits ? ['bps', 'Kbps', 'Mbps', 'Gbps'] : ['B/s', 'KB/s', 'MB/s', 'GB/s'];
    let idx = 0;
    let scaled = val;
    while (scaled >= 1024 && idx < units.length - 1) {
        scaled /= 1024;
        idx++;
    }
    const decimals = idx === 0 ? 0 : 1;
    return `${scaled.toFixed(decimals)} ${units[idx]}`;
}

/**
 * Short speed for the top bar: at most three digits and a unit, e.g. "0 B",
 * "512 B", "1.2 K", "45 K", "3.4 M". The arrow icon already says "per second".
 * Short text fits a small fixed width, so the bar never shifts.
 */
function formatRateCompact(bytesPerSec, unitMode) {
    const isBits = unitMode === 'bits-per-sec';
    let v = Math.max(0, isBits ? bytesPerSec * 8 : bytesPerSec);
    const units = isBits ? ['b', 'K', 'M', 'G'] : ['B', 'K', 'M', 'G'];
    let idx = 0;
    // Step up at 1000 (not 1024) so no value ever needs four digits.
    while (v >= 999.5 && idx < units.length - 1) {
        v /= 1024;
        idx++;
    }
    const text = idx > 0 && v < 9.95 ? v.toFixed(1) : `${Math.round(v)}`;
    return `${text} ${units[idx]}`;
}

function formatTemp(celsius, unitMode) {
    if (celsius === null || celsius === undefined) return 'N/A';
    if (unitMode === 'fahrenheit') {
        return `${Math.round((celsius * 9) / 5 + 32)}°F`;
    }
    return `${Math.round(celsius)}°C`;
}

function formatLimits(fiveHour, weekly) {
    const parts = [];
    if (fiveHour != null)
        parts.push(`5h ${Math.round(fiveHour)}%`);
    if (weekly != null)
        parts.push(`Wk ${Math.round(weekly)}%`);
    return parts.join(' · ');
}

function hasLimits(ai) {
    return Boolean(ai) && (ai.five_hour_pct != null || ai.seven_day_pct != null);
}

function formatUsd(v) {
    const n = Math.max(0, v ?? 0);
    if (n < 100) return `$${n.toFixed(2)}`;
    if (n < 1000) return `$${Math.round(n)}`;
    return `$${(n / 1000).toFixed(1)}k`;
}

function formatTokens(n) {
    const v = Math.max(0, n ?? 0);
    if (v < 1000) return `${v}`;
    if (v < 1e6) return `${(v / 1e3).toFixed(1)}K`;
    if (v < 1e9) return `${(v / 1e6).toFixed(2)}M`;
    return `${(v / 1e9).toFixed(2)}B`;
}

function formatGb(bytes) {
    return `${(bytes / 1073741824).toFixed(1)}`;
}

/** Green → amber → red as a percentage climbs past the warn / crit marks. */
function levelColor(pct, base, warn = 75, crit = 90) {
    if (pct >= crit) return COLORS.crit;
    if (pct >= warn) return COLORS.warn;
    return base;
}

/** A filled area chart of `values` scaled to `max` (or to the largest value). */
function drawSparkline(area, values, color, max = null) {
    const cr = area.get_context();
    const [w, h] = area.get_surface_size();
    const pts = values ?? [];
    if (pts.length >= 2 && w > 4 && h > 4) {
        const top = Math.max(max ?? 0, ...pts, 1e-9);
        const step = w / (pts.length - 1);
        const y = (v) => h - 1 - (Math.max(0, v) / top) * (h - 3);
        const [r, g, b] = color;

        cr.moveTo(0, y(pts[0]));
        pts.forEach((v, i) => cr.lineTo(i * step, y(v)));
        cr.lineTo(w, h);
        cr.lineTo(0, h);
        cr.closePath();
        const grad = new Cairo.LinearGradient(0, 0, 0, h);
        grad.addColorStopRGBA(0, r, g, b, 0.38);
        grad.addColorStopRGBA(1, r, g, b, 0.02);
        cr.setSource(grad);
        cr.fill();

        cr.moveTo(0, y(pts[0]));
        pts.forEach((v, i) => cr.lineTo(i * step, y(v)));
        cr.setSourceRGBA(r, g, b, 0.95);
        cr.setLineWidth(1.6);
        cr.setLineJoin(Cairo.LineJoin.ROUND);
        cr.stroke();
    }
    cr.$dispose();
}

/** A rounded progress bar: a faint track with `frac` of it filled. */
function drawBar(area, frac, color) {
    const cr = area.get_context();
    const [w, h] = area.get_surface_size();
    const r = h / 2;
    const rounded = (width) => {
        cr.newSubPath();
        cr.arc(r, r, r, Math.PI / 2, (3 * Math.PI) / 2);
        cr.arc(Math.max(r, width - r), r, r, (3 * Math.PI) / 2, Math.PI / 2);
        cr.closePath();
    };
    rounded(w);
    cr.setSourceRGBA(1, 1, 1, 0.1);
    cr.fill();
    const f = Math.max(0, Math.min(1, frac ?? 0));
    if (f > 0) {
        rounded(Math.max(h, w * f));
        cr.setSourceRGBA(color[0], color[1], color[2], 0.95);
        cr.fill();
    }
    cr.$dispose();
}

const KairoPanelIndicator = GObject.registerClass(
class KairoPanelIndicator extends PanelMenu.Button {
    _init(extensionPath) {
        super._init(0.0, 'Kairo Top Bar');

        this._extPath = extensionPath;
        this._proxy = null;
        this._snapshotSignalId = null;
        this._featuresSignalId = null;
        this._selectionId = null;
        this._watchNameId = null;
        this._snapshot = null;
        this._config = null;
        this._destroyed = false;
        this._lastPushedText = null;
        this._activeTab = 'system';
        this._netHist = { rx: [], tx: [] };

        this._box = new St.BoxLayout({
            style_class: 'panel-status-menu-box kairo-topbar-box',
        });
        this.add_child(this._box);

        this._pills = new Map();
        this._buildFallbackPill();
        this._buildMenu();

        this.menu.connect('open-state-changed', (_menu, isOpen) => {
            if (isOpen) {
                this._renderMenu();
                this._refreshClipboardList();
            }
        });

        this._connectSelectionBridge();
        this._watchDaemon();
    }

    // ── Icons ──────────────────────────────────────────────────────────────

    _bundledIcon(name) {
        return Gio.icon_new_for_string(`${this._extPath}/icons/${name}.svg`);
    }

    /** The extension's copy of an icon, else the daemon's (for items added later). */
    _iconFor(name, daemonPath) {
        const own = Gio.File.new_for_path(`${this._extPath}/icons/${name}.svg`);
        if (own.query_exists(null) || !daemonPath) return this._bundledIcon(name);
        return Gio.icon_new_for_string(daemonPath);
    }

    _icon(spec, size = 16, styleClass = 'kairo-icon') {
        const props = { icon_size: size, style_class: styleClass };
        if (spec.startsWith('kairo-')) props.gicon = this._bundledIcon(spec);
        else props.icon_name = spec;
        return new St.Icon(props);
    }

    // ── Top bar pills ──────────────────────────────────────────────────────

    _buildFallbackPill() {
        this._box.destroy_all_children();
        this._pills.clear();

        const pill = new St.BoxLayout({ style_class: 'kairo-pill' });
        const icon = new St.Icon({
            icon_name: 'utilities-system-monitor-symbolic',
            style_class: 'system-status-icon kairo-pill-icon',
        });
        const label = new St.Label({
            text: 'Kairo',
            y_align: Clutter.ActorAlign.CENTER,
            style_class: 'kairo-pill-label',
        });
        pill.add_child(icon);
        pill.add_child(label);
        this._box.add_child(pill);
        this._pills.set('fallback', { pill, icon, label });
    }

    _ensurePill(key, gicon, withLabel) {
        if (this._pills.has(key)) {
            return this._pills.get(key);
        }
        const pill = new St.BoxLayout({ style_class: 'kairo-pill' });
        const icon = new St.Icon({
            gicon,
            style_class: 'system-status-icon kairo-pill-icon',
        });
        pill.add_child(icon);
        let label = null;
        let lines = null;
        if (withLabel === 'stacked') {
            // Two small rows beside the icon (see STACKED).
            const spec = STACKED[key];
            const stack = new St.BoxLayout({
                vertical: true,
                y_align: Clutter.ActorAlign.CENTER,
                style_class: 'kairo-pill-stack',
            });
            lines = spec.tags.map(([tag, tagClass]) => {
                const row = new St.BoxLayout({ style_class: 'kairo-pill-stack-row' });
                row.add_child(new St.Label({ text: tag, style_class: `kairo-pill-stack-tag ${tagClass}`.trim() }));
                const value = new St.Label({
                    text: '–',
                    x_expand: true,
                    style_class: `kairo-pill-stack-value ${spec.valueClass ?? ''}`.trim(),
                });
                row.add_child(value);
                stack.add_child(row);
                return { row, value };
            });
            pill.add_child(stack);
        } else if (withLabel) {
            label = new St.Label({
                text: '…',
                y_align: Clutter.ActorAlign.CENTER,
                style_class: 'kairo-pill-label',
            });
            pill.add_child(label);
        }
        // Speeds change length every second; give them a fixed width so the
        // rest of the top bar does not shift.
        if (label && (key === 'network-down' || key === 'network-up'))
            label.add_style_class_name('kairo-pill-label-rate');
        this._box.add_child(pill);
        const entry = { pill, icon, label, lines };
        this._pills.set(key, entry);
        return entry;
    }

    _renderTopBar() {
        const snap = this._snapshot;
        if (!snap) return;

        const widgets = this._config?.top_bar?.widgets ?? [
            'cpu', 'memory', 'temperature', 'network-down', 'network-up', 'disk', 'keep-awake', 'mic-mute', 'clipboard',
        ];
        const showIcons = this._config?.top_bar?.show_icons ?? true;
        const tempUnit = this._config?.monitor?.temp_unit ?? 'celsius';
        const netUnit = this._config?.monitor?.network_unit ?? 'bytes-per-sec';

        // Items this version knows how to format itself.
        const known = new Map([
            ['cpu', [Boolean(snap.cpu), 'kairo-cpu-symbolic', () => `${Math.round(snap.cpu.total_pct)}%`]],
            ['memory', [Boolean(snap.memory), 'kairo-ram-symbolic', () => `${Math.round(snap.memory.used_pct)}%`]],
            ['temperature', [Boolean(snap.thermals), 'kairo-temp-symbolic', () => formatTemp(snap.thermals.primary_celsius, tempUnit)]],
            ['network-down', [Boolean(snap.network), 'kairo-down-symbolic', () => formatRateCompact(snap.network.rx_bytes_per_sec, netUnit)]],
            ['network-up', [Boolean(snap.network), 'kairo-up-symbolic', () => formatRateCompact(snap.network.tx_bytes_per_sec, netUnit)]],
            ['disk', [Boolean(snap.disks), 'kairo-disk-symbolic', () => snap.disks.primary_used_pct != null ? `${Math.round(snap.disks.primary_used_pct)}%` : 'N/A']],
            ['battery', [Boolean(snap.power?.batteries?.length), 'kairo-battery-symbolic', () => `${Math.round(snap.power.batteries[0].capacity_pct)}%`]],
            ['keep-awake', [true, 'kairo-awake-symbolic', null]],
            ['mic-mute', [snap.mic_muted !== null && snap.mic_muted !== undefined, snap.mic_muted ? 'kairo-mic-muted-symbolic' : 'kairo-mic-symbolic', null]],
            ['clipboard', [true, 'kairo-clipboard-symbolic', null]],
            ['ai-usage', [Boolean(snap.ai_usage), 'kairo-ai-symbolic', () => formatUsd(snap.ai_usage.today_cost_usd)]],
            ['ai-limits', [hasLimits(snap.ai_usage), 'kairo-ai-limit-symbolic', () => formatLimits(snap.ai_usage.five_hour_pct, snap.ai_usage.seven_day_pct)]],
            ['network', [Boolean(snap.network), 'kairo-net-symbolic', null]],
        ]);
        // Anything else is drawn exactly as the daemon describes it, so items added
        // to Kairo later show up without reloading this extension.
        const daemonItems = new Map((snap.top_bar_items ?? []).map((it) => [it.id, it]));

        let wantedOrder = widgets.filter((w) =>
            known.has(w) ? known.get(w)[0] : daemonItems.has(w)
        );
        // With both speeds on, show them as one two-row item where the first was.
        if (wantedOrder.includes('network-down') && wantedOrder.includes('network-up')) {
            wantedOrder = wantedOrder
                .map((w) => (w === 'network-down' || w === 'network-up' ? 'network' : w))
                .filter((w, i, all) => w !== 'network' || all.indexOf('network') === i);
        }
        const currentOrder = Array.from(this._pills.keys());
        if (currentOrder.length !== wantedOrder.length || currentOrder.some((k, i) => k !== wantedOrder[i])) {
            this._box.destroy_all_children();
            this._pills.clear();
            for (const key of wantedOrder) {
                if (known.has(key)) {
                    const [, iconName, labelFn] = known.get(key);
                    const mode = key in STACKED ? 'stacked' : Boolean(labelFn);
                    this._ensurePill(key, this._bundledIcon(iconName), mode);
                } else {
                    const item = daemonItems.get(key);
                    this._ensurePill(key, this._iconFor(item.icon, item.icon_path), true);
                }
            }
            if (wantedOrder.length === 0) {
                this._buildFallbackPill();
            }
        }

        for (const key of wantedOrder) {
            const pillObj = this._pills.get(key);
            if (!pillObj) continue;
            pillObj.icon.visible = showIcons;
            for (const cls of ['active', 'alert', 'private', 'ai'])
                pillObj.pill.remove_style_class_name(`kairo-pill-${cls}`);

            let style = '';
            if (known.has(key)) {
                const [, iconFile, labelFn] = known.get(key);
                pillObj.icon.gicon = this._bundledIcon(iconFile);
                if (pillObj.label && labelFn) pillObj.label.set_text(labelFn());
                if (pillObj.lines) {
                    STACKED[key].rows(snap, this._config).forEach(({ text, level }, i) => {
                        const { row, value } = pillObj.lines[i];
                        row.visible = text != null;
                        value.set_text(text ?? '–');
                        for (const cls of ['warn', 'crit'])
                            value.remove_style_class_name(`kairo-pill-stack-${cls}`);
                        if (level) value.add_style_class_name(`kairo-pill-stack-${level}`);
                    });
                }
                const ai = snap.ai_usage;
                if (key === 'keep-awake' && snap.keep_awake?.active) style = 'active';
                else if (key === 'mic-mute' && snap.mic_muted) style = 'alert';
                else if (key === 'clipboard' && snap.clipboard_private) style = 'private';
                else if (key === 'ai-usage' && ai?.active) style = 'ai';
                else if (key === 'ai-limits')
                    style = Math.max(ai?.five_hour_pct ?? 0, ai?.seven_day_pct ?? 0) >= 90 ? 'alert' : 'ai';
            } else {
                const item = daemonItems.get(key);
                if (pillObj.label) {
                    pillObj.label.set_text(item.text ?? '');
                    pillObj.label.visible = Boolean(item.text);
                }
                style = item.style ?? '';
            }
            if (['active', 'alert', 'private', 'ai'].includes(style))
                pillObj.pill.add_style_class_name(`kairo-pill-${style}`);
        }

        if (this.menu.isOpen) this._renderMenu();
    }

    // ── Dropdown menu ──────────────────────────────────────────────────────

    _buildMenu() {
        const item = new PopupMenu.PopupBaseMenuItem({
            reactive: false,
            can_focus: false,
            style_class: 'kairo-menu-item',
        });
        const root = new St.BoxLayout({
            vertical: true,
            x_expand: true,
            style_class: 'kairo-menu',
        });
        item.add_child(root);
        this.menu.addMenuItem(item);

        // Header: name, live status, open-panel button.
        const header = new St.BoxLayout({ style_class: 'kairo-menu-head' });
        header.add_child(this._icon('utilities-system-monitor-symbolic', 20, 'kairo-head-icon'));
        const titles = new St.BoxLayout({ vertical: true, x_expand: true });
        titles.add_child(new St.Label({ text: 'Kairo', style_class: 'kairo-head-title' }));
        this._statusLabel = new St.Label({ text: 'Waiting for daemon…', style_class: 'kairo-head-sub' });
        titles.add_child(this._statusLabel);
        header.add_child(titles);
        const openBtn = new St.Button({
            style_class: 'kairo-icon-button',
            child: this._icon('view-app-grid-symbolic', 16),
            accessible_name: 'Open Kairo',
            y_align: Clutter.ActorAlign.CENTER,
        });
        openBtn.connect('clicked', () => this._openPanel(this._panelTabFor(this._activeTab)));
        header.add_child(openBtn);
        root.add_child(header);

        // Tab bar.
        const tabBar = new St.BoxLayout({ style_class: 'kairo-tabs' });
        this._tabButtons = new Map();
        for (const [id, title] of TABS) {
            const btn = new St.Button({
                label: title,
                style_class: 'kairo-tab',
                x_expand: true,
                can_focus: true,
                toggle_mode: true,
            });
            btn.connect('clicked', () => this._selectTab(id));
            tabBar.add_child(btn);
            this._tabButtons.set(id, btn);
        }
        root.add_child(tabBar);

        // Pages.
        this._pages = new Map([
            ['system', this._buildSystemPage()],
            ['ai', this._buildAiPage()],
            ['clipboard', this._buildClipboardPage()],
            ['controls', this._buildControlsPage()],
        ]);
        for (const page of this._pages.values()) root.add_child(page);
        this._selectTab(this._activeTab);
    }

    _selectTab(id) {
        this._activeTab = id;
        for (const [tab, btn] of this._tabButtons) {
            btn.checked = tab === id;
            if (tab === id) btn.add_style_class_name('kairo-tab-active');
            else btn.remove_style_class_name('kairo-tab-active');
        }
        for (const [tab, page] of this._pages) page.visible = tab === id;
        if (id === 'clipboard') this._refreshClipboardList();
        this._renderMenu();
    }

    _panelTabFor(tab) {
        return { system: 'system', ai: 'ai', clipboard: 'clipboard', controls: 'topbar' }[tab] ?? 'system';
    }

    _page() {
        return new St.BoxLayout({ vertical: true, style_class: 'kairo-page' });
    }

    _row() {
        return new St.BoxLayout({ style_class: 'kairo-row', x_expand: true });
    }

    /** A metric card: icon + title, big value, detail line, then a chart or bar. */
    _tile(title, iconName, { chart = false, bar = false, chartHeight = 34 } = {}) {
        const box = new St.BoxLayout({ vertical: true, style_class: 'kairo-tile', x_expand: true });
        const head = new St.BoxLayout({ style_class: 'kairo-tile-head' });
        head.add_child(this._icon(iconName, 14, 'kairo-tile-icon'));
        head.add_child(new St.Label({ text: title, style_class: 'kairo-tile-title', y_align: Clutter.ActorAlign.CENTER }));
        box.add_child(head);
        const value = new St.Label({ text: '—', style_class: 'kairo-tile-value' });
        box.add_child(value);
        const detail = new St.Label({ text: '', style_class: 'kairo-tile-detail' });
        detail.clutter_text.ellipsize = Pango.EllipsizeMode.END;
        box.add_child(detail);
        const tile = { box, value, detail, data: [], color: COLORS.cpu, max: null, frac: 0 };
        if (chart) {
            tile.chart = new St.DrawingArea({ style_class: 'kairo-chart', x_expand: true, height: chartHeight });
            tile.chart.connect('repaint', (a) => drawSparkline(a, tile.data, tile.color, tile.max));
            box.add_child(tile.chart);
        }
        if (bar) {
            tile.bar = new St.DrawingArea({ style_class: 'kairo-bar', x_expand: true, height: 6 });
            tile.bar.connect('repaint', (a) => drawBar(a, tile.frac, tile.color));
            box.add_child(tile.bar);
        }
        return tile;
    }

    /** A labelled usage bar row, e.g. "Current session · 46%". */
    _meterRow(title, subtitle) {
        const box = new St.BoxLayout({ vertical: true, style_class: 'kairo-meter-row' });
        const head = new St.BoxLayout();
        const titles = new St.BoxLayout({ vertical: true, x_expand: true });
        titles.add_child(new St.Label({ text: title, style_class: 'kairo-meter-title' }));
        titles.add_child(new St.Label({ text: subtitle, style_class: 'kairo-tile-detail' }));
        head.add_child(titles);
        const value = new St.Label({ text: '—', style_class: 'kairo-meter-value', y_align: Clutter.ActorAlign.CENTER });
        head.add_child(value);
        box.add_child(head);
        const meter = { box, value, frac: 0, color: COLORS.ai };
        meter.bar = new St.DrawingArea({ style_class: 'kairo-bar', x_expand: true, height: 8 });
        meter.bar.connect('repaint', (a) => drawBar(a, meter.frac, meter.color));
        box.add_child(meter.bar);
        return meter;
    }

    _linkButton(title, iconName, tab, extra = '') {
        const btn = new St.Button({ style_class: 'kairo-link', x_expand: true, can_focus: true });
        const row = new St.BoxLayout({ x_expand: true });
        row.add_child(this._icon(iconName, 16, 'kairo-link-icon'));
        const label = new St.Label({ text: title, x_expand: true, style_class: 'kairo-link-label', y_align: Clutter.ActorAlign.CENTER });
        row.add_child(label);
        const detail = new St.Label({ text: extra, style_class: 'kairo-link-detail', y_align: Clutter.ActorAlign.CENTER });
        row.add_child(detail);
        row.add_child(this._icon('go-next-symbolic', 12, 'kairo-link-arrow'));
        btn.set_child(row);
        btn.connect('clicked', () => this._openPanel(tab));
        btn._kairoDetail = detail;
        return btn;
    }

    _buildSystemPage() {
        const page = this._page();
        this._sys = {
            cpu: this._tile('CPU', 'kairo-cpu-symbolic', { chart: true }),
            memory: this._tile('Memory', 'kairo-ram-symbolic', { chart: true }),
            temperature: this._tile('Temperature', 'kairo-temp-symbolic', { bar: true }),
            disk: this._tile('Disk', 'kairo-disk-symbolic', { bar: true }),
            network: this._tile('Network', 'kairo-down-symbolic'),
            battery: this._tile('Battery', 'kairo-battery-symbolic', { bar: true }),
        };
        this._sys.cpu.color = COLORS.cpu;
        this._sys.cpu.max = 100;
        this._sys.memory.color = COLORS.memory;
        this._sys.memory.max = 100;
        this._sys.temperature.color = COLORS.temperature;
        this._sys.disk.color = COLORS.disk;
        this._sys.battery.color = COLORS.battery;

        // Network draws download and upload on one chart.
        const net = this._sys.network;
        net.chart = new St.DrawingArea({ style_class: 'kairo-chart', x_expand: true, height: 40 });
        net.chart.connect('repaint', (a) => {
            const top = Math.max(...this._netHist.rx, ...this._netHist.tx, 1024);
            drawSparkline(a, this._netHist.rx, COLORS.down, top);
            drawSparkline(a, this._netHist.tx, COLORS.up, top);
        });
        net.box.add_child(net.chart);

        const r1 = this._row();
        r1.add_child(this._sys.cpu.box);
        r1.add_child(this._sys.memory.box);
        const r2 = this._row();
        r2.add_child(this._sys.temperature.box);
        r2.add_child(this._sys.disk.box);
        page.add_child(r1);
        page.add_child(r2);
        page.add_child(net.box);
        page.add_child(this._sys.battery.box);
        return page;
    }

    _buildAiPage() {
        const page = this._page();
        const ai = {};

        ai.off = new St.BoxLayout({ vertical: true, style_class: 'kairo-empty' });
        ai.off.add_child(this._icon('kairo-ai-symbolic', 32, 'kairo-empty-icon'));
        ai.off.add_child(new St.Label({ text: 'AI Usage is off', style_class: 'kairo-empty-title' }));
        const offBody = new St.Label({
            text: 'Track Claude Code cost and your plan limits. Turn it on in Kairo.',
            style_class: 'kairo-tile-detail',
        });
        offBody.clutter_text.line_wrap = true;
        ai.off.add_child(offBody);
        ai.off.add_child(this._linkButton('Open AI Usage', 'kairo-ai-symbolic', 'ai'));
        page.add_child(ai.off);

        ai.on = new St.BoxLayout({ vertical: true });
        const today = new St.BoxLayout({ style_class: 'kairo-tile kairo-ai-hero' });
        const todayText = new St.BoxLayout({ vertical: true, x_expand: true });
        todayText.add_child(new St.Label({ text: 'Today · estimated cost', style_class: 'kairo-tile-title' }));
        ai.cost = new St.Label({ text: '—', style_class: 'kairo-hero-value' });
        todayText.add_child(ai.cost);
        ai.costDetail = new St.Label({ text: '', style_class: 'kairo-tile-detail' });
        todayText.add_child(ai.costDetail);
        today.add_child(todayText);
        ai.status = new St.Label({ text: '', style_class: 'kairo-chip', y_align: Clutter.ActorAlign.START });
        today.add_child(ai.status);
        ai.on.add_child(today);

        const limits = new St.BoxLayout({ vertical: true, style_class: 'kairo-tile' });
        const lhead = new St.BoxLayout({ style_class: 'kairo-tile-head' });
        lhead.add_child(this._icon('kairo-ai-limit-symbolic', 14, 'kairo-tile-icon'));
        lhead.add_child(new St.Label({ text: 'Plan limits', style_class: 'kairo-tile-title', y_align: Clutter.ActorAlign.CENTER }));
        limits.add_child(lhead);
        ai.five = this._meterRow('Current session', 'Rolling 5-hour window');
        ai.week = this._meterRow('Weekly', 'All models');
        limits.add_child(ai.five.box);
        limits.add_child(ai.week.box);
        ai.limitsNote = new St.Label({ text: '', style_class: 'kairo-tile-detail' });
        ai.limitsNote.clutter_text.line_wrap = true;
        limits.add_child(ai.limitsNote);
        ai.on.add_child(limits);

        const week = this._tile('Last 7 days', 'kairo-ai-symbolic');
        ai.weekTile = week;
        ai.on.add_child(week.box);
        ai.on.add_child(this._linkButton('Open AI Usage', 'kairo-ai-symbolic', 'ai'));
        page.add_child(ai.on);

        this._ai = ai;
        return page;
    }

    _buildClipboardPage() {
        const page = this._page();
        const privBtn = new St.Button({ style_class: 'kairo-link', x_expand: true, can_focus: true });
        const row = new St.BoxLayout({ x_expand: true });
        row.add_child(this._icon('kairo-clipboard-symbolic', 16, 'kairo-link-icon'));
        const titles = new St.BoxLayout({ vertical: true, x_expand: true });
        titles.add_child(new St.Label({ text: 'Private mode', style_class: 'kairo-link-label' }));
        this._privSub = new St.Label({ text: '', style_class: 'kairo-tile-detail' });
        titles.add_child(this._privSub);
        row.add_child(titles);
        this._privSwitch = new PopupMenu.Switch(false);
        this._privSwitch.y_align = Clutter.ActorAlign.CENTER;
        row.add_child(this._privSwitch);
        privBtn.set_child(row);
        privBtn.connect('clicked', () => {
            const cur = Boolean(this._snapshot?.clipboard_private);
            this._privSwitch.state = !cur;
            this._callDaemon('SetClipboardPrivate', '(b)', [!cur]);
        });
        page.add_child(privBtn);

        page.add_child(new St.Label({ text: 'Recent', style_class: 'kairo-section-title' }));
        this._clipList = new St.BoxLayout({ vertical: true, style_class: 'kairo-clip-list' });
        page.add_child(this._clipList);
        this._clipLink = this._linkButton('Clipboard History', 'kairo-clipboard-symbolic', 'clipboard');
        page.add_child(this._clipLink);
        return page;
    }

    _toggleCard(title, iconName, onClick) {
        const btn = new St.Button({ style_class: 'kairo-toggle', x_expand: true, can_focus: true });
        const box = new St.BoxLayout({ vertical: true, x_expand: true });
        const icon = this._icon(iconName, 18, 'kairo-toggle-icon');
        box.add_child(icon);
        box.add_child(new St.Label({ text: title, style_class: 'kairo-toggle-title' }));
        const sub = new St.Label({ text: '', style_class: 'kairo-toggle-sub' });
        box.add_child(sub);
        btn.set_child(box);
        btn.connect('clicked', onClick);
        return { btn, icon, sub };
    }

    _buildControlsPage() {
        const page = this._page();
        this._ctl = {
            awake: this._toggleCard('Keep Awake', 'kairo-awake-symbolic',
                () => this._callDaemon('ToggleKeepAwake', '(u)', [30])),
            mic: this._toggleCard('Microphone', 'kairo-mic-symbolic',
                () => this._callDaemon('ToggleMicMute', '()', [])),
        };
        const r1 = this._row();
        r1.add_child(this._ctl.awake.btn);
        r1.add_child(this._ctl.mic.btn);
        page.add_child(r1);

        this._ctl.volume = this._meterRow('Volume', 'Default output');
        this._ctl.volume.color = COLORS.cpu;
        this._ctl.brightness = this._meterRow('Brightness', 'Built-in display');
        this._ctl.brightness.color = COLORS.warn;
        const levels = new St.BoxLayout({ vertical: true, style_class: 'kairo-tile' });
        levels.add_child(this._ctl.volume.box);
        levels.add_child(this._ctl.brightness.box);
        page.add_child(levels);

        page.add_child(new St.Label({ text: 'Open in Kairo', style_class: 'kairo-section-title' }));
        for (const [title, icon, tab] of [
            ['Audio Mixer', 'audio-volume-high-symbolic', 'mixer'],
            ['Energy & Display', 'display-brightness-symbolic', 'energy'],
            ['Snippets, Scratchpad & Cleaner', 'applications-utilities-symbolic', 'tools'],
            ['Top Bar Items', 'preferences-desktop-display-symbolic', 'topbar'],
            ['Features & Settings', 'emblem-system-symbolic', 'settings'],
        ])
            page.add_child(this._linkButton(title, icon, tab));

        const quit = new St.Button({ style_class: 'kairo-link kairo-quit', x_expand: true, can_focus: true });
        const qrow = new St.BoxLayout({ x_expand: true });
        qrow.add_child(this._icon('system-shutdown-symbolic', 16, 'kairo-link-icon'));
        const qtext = new St.BoxLayout({ vertical: true, x_expand: true });
        qtext.add_child(new St.Label({ text: 'Quit Kairo', style_class: 'kairo-link-label' }));
        qtext.add_child(new St.Label({
            text: 'Stops monitoring and clipboard history until you open Kairo again',
            style_class: 'kairo-tile-detail',
        }));
        qrow.add_child(qtext);
        quit.set_child(qrow);
        quit.connect('clicked', () => {
            this.menu.close();
            this._callDaemon('Quit', '()', []);
        });
        this._quitButton = quit;
        page.add_child(quit);
        return page;
    }

    /** Updates the visible page; skipped while the menu is closed. */
    _renderMenu() {
        const snap = this._snapshot;
        if (!this._statusLabel) return;
        if (!snap) {
            this._statusLabel.set_text(this._proxy ? 'Waiting for data…' : 'Daemon offline — open Kairo to start it');
            return;
        }
        this._statusLabel.set_text(snap.top_bar_summary || 'Live');
        if (!this.menu.isOpen) return;

        if (this._activeTab === 'system') this._renderSystem(snap);
        else if (this._activeTab === 'ai') this._renderAi(snap);
        else if (this._activeTab === 'clipboard') this._renderClipboard(snap);
        else this._renderControls(snap);
    }

    _renderSystem(snap) {
        const s = this._sys;
        const tempUnit = this._config?.monitor?.temp_unit ?? 'celsius';
        const netUnit = this._config?.monitor?.network_unit ?? 'bytes-per-sec';

        s.cpu.box.visible = Boolean(snap.cpu);
        if (snap.cpu) {
            const c = snap.cpu;
            s.cpu.value.set_text(`${c.total_pct.toFixed(0)}%`);
            const ghz = c.freq_mhz ? ` · ${(c.freq_mhz / 1000).toFixed(2)} GHz` : '';
            s.cpu.detail.set_text(`${c.core_count} cores${ghz}`);
            s.cpu.data = c.history ?? [];
            s.cpu.color = levelColor(c.total_pct, COLORS.cpu, 80, 95);
            s.cpu.chart.queue_repaint();
        }
        s.memory.box.visible = Boolean(snap.memory);
        if (snap.memory) {
            const m = snap.memory;
            s.memory.value.set_text(`${m.used_pct.toFixed(0)}%`);
            s.memory.detail.set_text(`${formatGb(m.used_bytes)} / ${formatGb(m.total_bytes)} GB`);
            s.memory.data = m.history ?? [];
            s.memory.color = levelColor(m.used_pct, COLORS.memory, 80, 92);
            s.memory.chart.queue_repaint();
        }
        const t = snap.thermals;
        s.temperature.box.visible = t?.primary_celsius != null;
        if (t?.primary_celsius != null) {
            s.temperature.value.set_text(formatTemp(t.primary_celsius, tempUnit));
            s.temperature.detail.set_text(t.primary_label ?? '');
            s.temperature.frac = t.primary_celsius / 100;
            s.temperature.color = levelColor(t.primary_celsius, COLORS.temperature, 80, 90);
            s.temperature.bar.queue_repaint();
        }
        const d = snap.disks;
        s.disk.box.visible = d?.primary_used_pct != null;
        if (d?.primary_used_pct != null) {
            const vol = (d.volumes ?? []).find((v) => v.mount_point === d.primary_mount);
            s.disk.value.set_text(`${Math.round(d.primary_used_pct)}%`);
            s.disk.detail.set_text(vol
                ? `${formatGb(vol.available_bytes)} GB free on ${d.primary_mount}`
                : d.primary_mount);
            s.disk.frac = d.primary_used_pct / 100;
            s.disk.color = levelColor(d.primary_used_pct, COLORS.disk, 85, 95);
            s.disk.bar.queue_repaint();
        }
        const n = snap.network;
        s.network.box.visible = Boolean(n);
        if (n) {
            s.network.value.set_text(`↓ ${formatRate(n.rx_bytes_per_sec, netUnit)}   ↑ ${formatRate(n.tx_bytes_per_sec, netUnit)}`);
            s.network.detail.set_text([n.active_interface, n.local_ipv4].filter(Boolean).join(' · ') || 'No active connection');
            s.network.chart.queue_repaint();
        }
        const b = snap.power?.batteries?.[0];
        s.battery.box.visible = Boolean(b);
        if (b) {
            s.battery.value.set_text(`${Math.round(b.capacity_pct)}%`);
            const left = b.time_remaining_mins ? ` · ${Math.floor(b.time_remaining_mins / 60)}h ${b.time_remaining_mins % 60}m left` : '';
            s.battery.detail.set_text(`${b.status}${left}`);
            s.battery.frac = b.capacity_pct / 100;
            s.battery.color = b.capacity_pct <= 15 ? COLORS.crit : COLORS.battery;
            s.battery.bar.queue_repaint();
        }
    }

    _renderAi(snap) {
        const ai = this._ai;
        const a = snap.ai_usage;
        ai.off.visible = !a;
        ai.on.visible = Boolean(a);
        if (!a) return;

        ai.cost.set_text(formatUsd(a.today_cost_usd));
        ai.costDetail.set_text(`${formatTokens(a.today_tokens)} tokens · ${a.today_requests} requests`);
        ai.status.set_text(a.active ? 'Active now' : 'Idle');
        if (a.active) ai.status.add_style_class_name('kairo-chip-on');
        else ai.status.remove_style_class_name('kairo-chip-on');

        const setMeter = (m, pct, base) => {
            m.value.set_text(pct == null ? '—' : `${Math.round(pct)}%`);
            m.frac = (pct ?? 0) / 100;
            m.color = levelColor(pct ?? 0, base);
            m.bar.queue_repaint();
        };
        setMeter(ai.five, a.five_hour_pct, COLORS.ai);
        setMeter(ai.week, a.seven_day_pct, COLORS.weekly);
        ai.limitsNote.set_text(hasLimits(a)
            ? 'From the Claude desktop app · updates about every 15 min'
            : 'Open the Claude desktop app to see plan limits');

        ai.weekTile.value.set_text(formatUsd(a.last_7_days_cost_usd));
        ai.weekTile.detail.set_text(`${formatUsd(a.last_7_days_cost_usd / 7)} per day on average`);
    }

    _renderClipboard(snap) {
        const priv = Boolean(snap.clipboard_private);
        this._privSwitch.state = priv;
        this._privSub.set_text(priv ? 'Paused — new copies are not saved' : 'Saving new copies');
        this._clipLink._kairoDetail.set_text(`${snap.clipboard_count ?? 0} items`);
    }

    _renderControls(snap) {
        const c = this._ctl;
        const ka = snap.keep_awake;
        c.awake.sub.set_text(ka?.active ? `On · ${ka.mode_label}` : 'Off · tap for 30 min');
        if (ka?.active) c.awake.btn.add_style_class_name('kairo-toggle-on');
        else c.awake.btn.remove_style_class_name('kairo-toggle-on');

        const muted = Boolean(snap.mic_muted);
        c.mic.btn.visible = snap.mic_muted != null;
        c.mic.sub.set_text(muted ? 'Muted' : 'On');
        c.mic.icon.gicon = this._bundledIcon(muted ? 'kairo-mic-muted-symbolic' : 'kairo-mic-symbolic');
        if (muted) c.mic.btn.add_style_class_name('kairo-toggle-alert');
        else c.mic.btn.remove_style_class_name('kairo-toggle-alert');

        const vol = snap.audio_volume_pct;
        c.volume.box.visible = vol != null;
        if (vol != null) {
            c.volume.value.set_text(snap.audio_muted ? 'Muted' : `${vol}%`);
            c.volume.frac = snap.audio_muted ? 0 : Math.min(vol, 150) / 150;
            c.volume.bar.queue_repaint();
        }
        const br = snap.brightness_pct;
        c.brightness.box.visible = br != null;
        if (br != null) {
            c.brightness.value.set_text(`${br}%`);
            c.brightness.frac = br / 100;
            c.brightness.bar.queue_repaint();
        }
    }

    _refreshClipboardList() {
        if (!this._clipList || !this.menu.isOpen || this._activeTab !== 'clipboard') return;
        if (!this._proxy) return;
        this._proxy.GetClipboardHistoryRemote('', false, 6, ([json], err) => {
            if (err || !json || this._destroyed) return;
            let items = [];
            try {
                items = JSON.parse(json);
            } catch (_e) {
                return;
            }
            this._clipList.destroy_all_children();
            if (!items.length) {
                this._clipList.add_child(new St.Label({ text: 'Nothing copied yet', style_class: 'kairo-tile-detail' }));
                return;
            }
            for (const entry of items) {
                const btn = new St.Button({ style_class: 'kairo-clip-row', x_expand: true, can_focus: true });
                const row = new St.BoxLayout({ x_expand: true });
                if (entry.pinned) row.add_child(this._icon('starred-symbolic', 12, 'kairo-clip-pin'));
                const label = new St.Label({
                    text: (entry.preview ?? '').replace(/\s+/g, ' ').trim(),
                    x_expand: true,
                    style_class: 'kairo-clip-text',
                });
                label.clutter_text.ellipsize = Pango.EllipsizeMode.END;
                row.add_child(label);
                btn.set_child(row);
                btn.connect('clicked', () => {
                    if (entry.text_content) {
                        this._lastPushedText = entry.text_content;
                        St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, entry.text_content);
                    }
                    this._callDaemon('SelectClipboardItem', '(xb)', [entry.id, false]);
                    this.menu.close();
                });
                this._clipList.add_child(btn);
            }
        });
    }

    // ── Daemon connection ──────────────────────────────────────────────────

    _watchDaemon() {
        this._watchNameId = Gio.bus_watch_name(
            Gio.BusType.SESSION,
            KAIRO_BUS,
            Gio.BusNameWatcherFlags.NONE,
            () => this._connectProxy(),
            () => this._onDaemonVanished()
        );
    }

    _onDaemonVanished() {
        this._disconnectProxy();
        this._snapshot = null;
        this._buildFallbackPill();
        this._renderMenu();
    }

    _connectProxy() {
        if (this._destroyed || this._proxy) return;
        new KairoProxy(
            Gio.DBus.session,
            KAIRO_BUS,
            KAIRO_PATH,
            (proxy, error) => {
                if (error || this._destroyed) return;
                this._proxy = proxy;
                this._snapshotSignalId = proxy.connectSignal('SnapshotUpdated', (_p, _s, [json]) => {
                    this._applySnapshotJson(json);
                });
                this._featuresSignalId = proxy.connectSignal('FeaturesChanged', () => {
                    this._fetchConfig();
                });
                this._fetchConfig();
                proxy.GetSnapshotJsonRemote(([json], err) => {
                    if (!err && json) this._applySnapshotJson(json);
                });
            }
        );
    }

    _disconnectProxy() {
        if (this._proxy) {
            if (this._snapshotSignalId) this._proxy.disconnectSignal(this._snapshotSignalId);
            if (this._featuresSignalId) this._proxy.disconnectSignal(this._featuresSignalId);
        }
        this._snapshotSignalId = null;
        this._featuresSignalId = null;
        this._proxy = null;
    }

    _fetchConfig() {
        if (!this._proxy) return;
        this._proxy.GetConfigJsonRemote(([json], err) => {
            if (err || !json) return;
            try {
                this._config = JSON.parse(json);
                this._renderTopBar();
            } catch (_e) {}
        });
    }

    _applySnapshotJson(json) {
        try {
            this._snapshot = JSON.parse(json);
        } catch (_e) {
            return;
        }
        const n = this._snapshot.network;
        if (n) {
            this._netHist.rx.push(n.rx_bytes_per_sec);
            this._netHist.tx.push(n.tx_bytes_per_sec);
            if (this._netHist.rx.length > NET_HISTORY) this._netHist.rx.shift();
            if (this._netHist.tx.length > NET_HISTORY) this._netHist.tx.shift();
        }
        this._renderTopBar();
    }

    _connectSelectionBridge() {
        const selection = Shell.Global.get().get_display().get_selection();
        this._selection = selection;
        this._selectionId = selection.connect('owner-changed', (_sel, selType, _src) => {
            if (selType !== Meta.SelectionType.SELECTION_CLIPBOARD) return;
            if (!this._proxy || this._destroyed) return;
            St.Clipboard.get_default().get_text(St.ClipboardType.CLIPBOARD, (_cb, text) => {
                if (!text || text === this._lastPushedText) return;
                this._lastPushedText = text;
                const focused = Shell.Global.get().display.focusWindow;
                const wmClass = focused?.get_wm_class() ?? '';
                this._callDaemon('PushClipboardText', '(ss)', [text, wmClass]);
            });
        });
    }

    _callDaemon(method, _sig, args) {
        if (!this._proxy) return;
        try {
            this._proxy[`${method}Remote`](...args, () => {});
        } catch (_e) {}
    }

    _openPanel(tab) {
        this.menu.close();
        if (this._proxy) {
            this._callDaemon('OpenPanel', '(s)', [tab]);
            return;
        }
        try {
            const flag = tab === 'settings' ? '--settings' : `--panel=${tab}`;
            Gio.Subprocess.new(['kairo', flag], Gio.SubprocessFlags.NONE);
        } catch (_e) {}
    }

    destroy() {
        this._destroyed = true;
        if (this._watchNameId) {
            Gio.bus_unwatch_name(this._watchNameId);
            this._watchNameId = null;
        }
        if (this._selection && this._selectionId) {
            this._selection.disconnect(this._selectionId);
            this._selectionId = null;
        }
        this._disconnectProxy();
        super.destroy();
    }
});

export default class KairoTopBarExtension extends Extension {
    enable() {
        this._indicator = new KairoPanelIndicator(this.path);
        Main.panel.addToStatusArea('kairo-topbar', this._indicator, 1, 'right');
    }

    disable() {
        if (this._indicator) {
            this._indicator.destroy();
            this._indicator = null;
        }
    }
}
