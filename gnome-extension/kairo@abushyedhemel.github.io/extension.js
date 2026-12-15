// SPDX-License-Identifier: GPL-3.0-or-later

import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GObject from 'gi://GObject';
import Meta from 'gi://Meta';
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

function formatTemp(celsius, unitMode) {
    if (celsius === null || celsius === undefined) return 'N/A';
    if (unitMode === 'fahrenheit') {
        return `${Math.round((celsius * 9) / 5 + 32)}°F`;
    }
    return `${Math.round(celsius)}°C`;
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

        this._box = new St.BoxLayout({
            style_class: 'panel-status-menu-box kairo-topbar-box',
        });
        this.add_child(this._box);

        this._pills = new Map();
        this._buildFallbackPill();
        this._buildMenuSkeleton();

        this.menu.connect('open-state-changed', (_menu, isOpen) => {
            if (isOpen) {
                this._refreshClipboardSection();
            }
        });

        this._connectSelectionBridge();
        this._watchDaemon();
    }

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

    _ensurePill(key, iconFile, withLabel) {
        if (this._pills.has(key)) {
            return this._pills.get(key);
        }
        const pill = new St.BoxLayout({ style_class: 'kairo-pill' });
        const icon = new St.Icon({
            gicon: Gio.icon_new_for_string(`${this._extPath}/icons/${iconFile}.svg`),
            style_class: 'system-status-icon kairo-pill-icon',
        });
        pill.add_child(icon);
        let label = null;
        if (withLabel) {
            label = new St.Label({
                text: '…',
                y_align: Clutter.ActorAlign.CENTER,
                style_class: 'kairo-pill-label',
            });
            pill.add_child(label);
        }
        this._box.add_child(pill);
        const entry = { pill, icon, label };
        this._pills.set(key, entry);
        return entry;
    }

    _makeIconMenuItem(text, iconSpec, isBundledSvg = true, reactive = true) {
        const item = new PopupMenu.PopupMenuItem(text, { reactive });
        const iconProps = {
            style_class: 'popup-menu-icon',
            icon_size: 16,
        };
        if (isBundledSvg) {
            iconProps.gicon = Gio.icon_new_for_string(`${this._extPath}/icons/${iconSpec}.svg`);
        } else {
            iconProps.icon_name = iconSpec;
        }
        const icon = new St.Icon(iconProps);
        item.insert_child_at_index(icon, 1);
        item._kairoIcon = icon;
        return item;
    }

    _buildMenuSkeleton() {
        this._headerItem = this._makeIconMenuItem(
            'Kairo — Waiting for daemon',
            'utilities-system-monitor-symbolic',
            false,
            false
        );
        this._headerItem.label.add_style_class_name('kairo-menu-header');
        this.menu.addMenuItem(this._headerItem);

        this._metricRows = new Map();
        const liveMetrics = [
            ['cpu', 'kairo-cpu-symbolic', 'CPU: …', 'system'],
            ['memory', 'kairo-ram-symbolic', 'RAM: …', 'system'],
            ['temperature', 'kairo-temp-symbolic', 'Temperature: …', 'system'],
            ['network-down', 'kairo-down-symbolic', 'Download: …', 'system'],
            ['network-up', 'kairo-up-symbolic', 'Upload: …', 'system'],
            ['disk', 'kairo-disk-symbolic', 'Disk: …', 'system'],
            ['battery', 'kairo-battery-symbolic', 'Battery: …', 'energy'],
        ];
        for (const [key, iconFile, placeholder, tab] of liveMetrics) {
            const mi = this._makeIconMenuItem(placeholder, iconFile, true, true);
            mi.connect('activate', () => this._openPanel(tab));
            mi.visible = false;
            this.menu.addMenuItem(mi);
            this._metricRows.set(key, mi);
        }

        this.menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());

        this._keepAwakeItem = this._makeIconMenuItem(
            'Keep Awake (30 min) — Off',
            'kairo-awake-symbolic',
            true,
            true
        );
        this._keepAwakeItem.connect('activate', () => this._callDaemon('ToggleKeepAwake', '(u)', [30]));
        this.menu.addMenuItem(this._keepAwakeItem);

        this._micMuteItem = this._makeIconMenuItem(
            'Mute Microphone — Active',
            'kairo-mic-symbolic',
            true,
            true
        );
        this._micMuteItem.connect('activate', () => this._callDaemon('ToggleMicMute', '()', []));
        this.menu.addMenuItem(this._micMuteItem);

        this._privateClipItem = this._makeIconMenuItem(
            'Clipboard Mode — Active',
            'kairo-clipboard-symbolic',
            true,
            true
        );
        this._privateClipItem.connect('activate', () => {
            const cur = Boolean(this._snapshot?.clipboard_private);
            this._callDaemon('SetClipboardPrivate', '(b)', [!cur]);
        });
        this.menu.addMenuItem(this._privateClipItem);

        this.menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());
        this._clipHeader = this._makeIconMenuItem(
            'Recent Clipboard',
            'kairo-clipboard-symbolic',
            true,
            false
        );
        this._clipHeader.label.add_style_class_name('kairo-menu-sub');
        this.menu.addMenuItem(this._clipHeader);

        this._clipSection = new PopupMenu.PopupMenuSection();
        this.menu.addMenuItem(this._clipSection);

        this.menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());
        this._sectionItems = new Map();
        for (const [key, title, iconSpec, isSvg, tab] of [
            ['system', 'System Monitor', 'utilities-system-monitor-symbolic', false, 'system'],
            ['clipboard', 'Clipboard History', 'kairo-clipboard-symbolic', true, 'clipboard'],
            ['mixer', 'Audio Mixer', 'audio-volume-high-symbolic', false, 'mixer'],
            ['energy', 'Energy & Brightness', 'display-brightness-symbolic', false, 'energy'],
            ['tools', 'Snippets, Scratchpad & Cleaner', 'applications-utilities-symbolic', false, 'tools'],
            ['topbar', 'Configure Top Bar Items…', 'preferences-desktop-display-symbolic', false, 'topbar'],
            ['settings', 'Features Hub & Settings', 'emblem-system-symbolic', false, 'settings'],
        ]) {
            const item = this._makeIconMenuItem(title, iconSpec, isSvg, true);
            item.connect('activate', () => this._openPanel(tab));
            this.menu.addMenuItem(item);
            this._sectionItems.set(key, item);
        }
    }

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
        if (this._headerItem) {
            this._headerItem.label.set_text('Kairo daemon offline — click below to launch');
        }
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
            this._renderTopBar();
        } catch (_e) {}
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

        const activeKeys = [];
        const candidates = [
            ['cpu', Boolean(snap.cpu), 'kairo-cpu-symbolic', () => `${Math.round(snap.cpu.total_pct)}%`],
            ['memory', Boolean(snap.memory), 'kairo-ram-symbolic', () => `${Math.round(snap.memory.used_pct)}%`],
            ['temperature', Boolean(snap.thermals), 'kairo-temp-symbolic', () => formatTemp(snap.thermals.primary_celsius, tempUnit)],
            ['network-down', Boolean(snap.network), 'kairo-down-symbolic', () => formatRate(snap.network.rx_bytes_per_sec, netUnit)],
            ['network-up', Boolean(snap.network), 'kairo-up-symbolic', () => formatRate(snap.network.tx_bytes_per_sec, netUnit)],
            ['disk', Boolean(snap.disks), 'kairo-disk-symbolic', () => snap.disks.primary_used_pct != null ? `${Math.round(snap.disks.primary_used_pct)}%` : 'N/A'],
            ['battery', Boolean(snap.power?.batteries?.length), 'kairo-battery-symbolic', () => `${Math.round(snap.power.batteries[0].capacity_pct)}%`],
            ['keep-awake', true, 'kairo-awake-symbolic', null],
            ['mic-mute', snap.mic_muted !== null && snap.mic_muted !== undefined, snap.mic_muted ? 'kairo-mic-muted-symbolic' : 'kairo-mic-symbolic', null],
            ['clipboard', true, 'kairo-clipboard-symbolic', null],
        ];

        const wantedOrder = widgets.filter((w) =>
            candidates.some(([k, enabled]) => k === w && enabled)
        );
        const currentOrder = Array.from(this._pills.keys());
        if (currentOrder.length !== wantedOrder.length || currentOrder.some((k, i) => k !== wantedOrder[i])) {
            this._box.destroy_all_children();
            this._pills.clear();
            for (const key of wantedOrder) {
                const [, , iconName, labelFn] = candidates.find(([k]) => k === key);
                this._ensurePill(key, iconName, Boolean(labelFn));
            }
            if (wantedOrder.length === 0) {
                this._buildFallbackPill();
            }
        }

        for (const key of wantedOrder) {
            const [, , iconFile, labelFn] = candidates.find(([k]) => k === key);
            const pillObj = this._pills.get(key);
            if (!pillObj) continue;
            pillObj.icon.visible = showIcons;
            pillObj.icon.gicon = Gio.icon_new_for_string(`${this._extPath}/icons/${iconFile}.svg`);
            if (pillObj.label && labelFn) {
                pillObj.label.set_text(labelFn());
            }
            pillObj.pill.remove_style_class_name('kairo-pill-active');
            pillObj.pill.remove_style_class_name('kairo-pill-alert');
            pillObj.pill.remove_style_class_name('kairo-pill-private');

            if (key === 'keep-awake' && snap.keep_awake?.active) {
                pillObj.pill.add_style_class_name('kairo-pill-active');
            } else if (key === 'mic-mute' && snap.mic_muted) {
                pillObj.pill.add_style_class_name('kairo-pill-alert');
            } else if (key === 'clipboard' && snap.clipboard_private) {
                pillObj.pill.add_style_class_name('kairo-pill-private');
            }
            activeKeys.push(key);
        }

        if (this._headerItem) {
            this._headerItem.label.set_text(snap.top_bar_summary || 'Kairo Active');
        }
        if (this._metricRows) {
            const updateMetric = (key, visible, text) => {
                const row = this._metricRows.get(key);
                if (!row) return;
                row.visible = Boolean(visible);
                if (visible) row.label.set_text(text);
            };
            updateMetric(
                'cpu',
                Boolean(snap.cpu),
                snap.cpu ? `CPU: ${snap.cpu.total_pct.toFixed(1)}% · ${snap.cpu.core_count} cores` : ''
            );
            updateMetric(
                'memory',
                Boolean(snap.memory),
                snap.memory
                    ? `RAM: ${Math.round(snap.memory.used_pct)}% · ${(snap.memory.used_bytes / 1073741824).toFixed(1)} / ${(snap.memory.total_bytes / 1073741824).toFixed(1)} GB`
                    : ''
            );
            updateMetric(
                'temperature',
                snap.thermals?.primary_celsius != null,
                snap.thermals ? `Temp (${snap.thermals.primary_label}): ${formatTemp(snap.thermals.primary_celsius, tempUnit)}` : ''
            );
            updateMetric(
                'network-down',
                Boolean(snap.network),
                snap.network ? `Download: ${formatRate(snap.network.rx_bytes_per_sec, netUnit)}` : ''
            );
            updateMetric(
                'network-up',
                Boolean(snap.network),
                snap.network ? `Upload: ${formatRate(snap.network.tx_bytes_per_sec, netUnit)}` : ''
            );
            updateMetric(
                'disk',
                snap.disks?.primary_used_pct != null,
                snap.disks ? `Disk (${snap.disks.primary_mount}): ${Math.round(snap.disks.primary_used_pct)}%` : ''
            );
            const bat = snap.power?.batteries?.[0];
            updateMetric(
                'battery',
                Boolean(bat),
                bat ? `Battery: ${Math.round(bat.capacity_pct)}% (${bat.status})` : ''
            );
        }
        if (this._sectionItems) {
            const clipRow = this._sectionItems.get('clipboard');
            if (clipRow) {
                clipRow.label.set_text(`Clipboard History — ${snap.clipboard_count ?? 0} items`);
            }
            const mixerRow = this._sectionItems.get('mixer');
            if (mixerRow) {
                const vol = snap.audio_muted ? 'Muted' : (snap.audio_volume_pct != null ? `Vol ${snap.audio_volume_pct}%` : 'Mixer');
                const mic = snap.mic_muted ? 'Mic Muted' : 'Mic On';
                mixerRow.label.set_text(`Audio Mixer — ${vol} · ${mic}`);
            }
            const energyRow = this._sectionItems.get('energy');
            if (energyRow) {
                const b = snap.brightness_pct != null ? `Brightness ${snap.brightness_pct}%` : '';
                energyRow.label.set_text(b ? `Energy & Brightness — ${b}` : 'Energy & Brightness');
            }
        }
        if (this._keepAwakeItem) {
            this._keepAwakeItem.label.set_text(
                snap.keep_awake?.active
                    ? `Keep Awake — Active (${snap.keep_awake.mode_label})`
                    : 'Keep Awake (30 min) — Off'
            );
        }
        if (this._micMuteItem) {
            const muted = Boolean(snap.mic_muted);
            this._micMuteItem.label.set_text(
                muted ? 'Mute Microphone — Muted' : 'Mute Microphone — Active'
            );
            if (this._micMuteItem._kairoIcon) {
                this._micMuteItem._kairoIcon.gicon = Gio.icon_new_for_string(
                    `${this._extPath}/icons/${muted ? 'kairo-mic-muted-symbolic' : 'kairo-mic-symbolic'}.svg`
                );
            }
        }
        if (this._privateClipItem) {
            this._privateClipItem.label.set_text(
                snap.clipboard_private ? 'Clipboard Mode — Private (Click to Resume)' : 'Clipboard Mode — Active (Click to Pause)'
            );
        }
    }

    _refreshClipboardSection() {
        this._clipSection.removeAll();
        if (!this._proxy) return;
        this._proxy.GetClipboardHistoryRemote('', false, 5, ([json], err) => {
            if (err || !json || this._destroyed) return;
            try {
                const items = JSON.parse(json);
                if (!items.length) {
                    this._clipSection.addMenuItem(
                        new PopupMenu.PopupMenuItem('Clipboard history empty', { reactive: false })
                    );
                    return;
                }
                for (const entry of items) {
                    const prefix = entry.pinned ? '★ ' : '';
                    const text = `${prefix}${entry.preview}`;
                    const mi = new PopupMenu.PopupMenuItem(text);
                    mi.connect('activate', () => {
                        if (entry.text_content) {
                            this._lastPushedText = entry.text_content;
                            St.Clipboard.get_default().set_text(
                                St.ClipboardType.CLIPBOARD,
                                entry.text_content
                            );
                        }
                        this._callDaemon('SelectClipboardItem', '(xb)', [entry.id, false]);
                    });
                    this._clipSection.addMenuItem(mi);
                }
            } catch (_e) {}
        });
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
