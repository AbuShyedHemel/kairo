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

    _buildMenuSkeleton() {
        this._headerItem = new PopupMenu.PopupMenuItem('Kairo — Waiting for daemon', { reactive: false });
        this._headerItem.label.add_style_class_name('kairo-menu-header');
        this.menu.addMenuItem(this._headerItem);
        this.menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());

        this._keepAwakeItem = new PopupMenu.PopupMenuItem('Keep Awake (30 min)');
        this._keepAwakeItem.connect('activate', () => this._callDaemon('ToggleKeepAwake', '(u)', [30]));
        this.menu.addMenuItem(this._keepAwakeItem);

        this._micMuteItem = new PopupMenu.PopupMenuItem('Toggle Mic Mute');
        this._micMuteItem.connect('activate', () => this._callDaemon('ToggleMicMute', '()', []));
        this.menu.addMenuItem(this._micMuteItem);

        this._privateClipItem = new PopupMenu.PopupMenuItem('Toggle Private Clipboard');
        this._privateClipItem.connect('activate', () => {
            const cur = Boolean(this._snapshot?.clipboard_private);
            this._callDaemon('SetClipboardPrivate', '(b)', [!cur]);
        });
        this.menu.addMenuItem(this._privateClipItem);

        this.menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());
        this._clipHeader = new PopupMenu.PopupMenuItem('Recent Clipboard', { reactive: false });
        this._clipHeader.label.add_style_class_name('kairo-menu-sub');
        this.menu.addMenuItem(this._clipHeader);

        this._clipSection = new PopupMenu.PopupMenuSection();
        this.menu.addMenuItem(this._clipSection);

        this.menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());
        for (const [title, tab] of [
            ['System Monitor', 'system'],
            ['Clipboard History', 'clipboard'],
            ['Audio Mixer', 'mixer'],
            ['Energy & Display', 'energy'],
            ['Tools (Snippets / Scratchpad / Cleaner)', 'tools'],
            ['Features Hub & Settings', 'settings'],
        ]) {
            const item = new PopupMenu.PopupMenuItem(title);
            item.connect('activate', () => this._openPanel(tab));
            this.menu.addMenuItem(item);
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
        if (this._keepAwakeItem) {
            this._keepAwakeItem.label.set_text(
                snap.keep_awake?.active
                    ? `Stop Keep Awake (${snap.keep_awake.mode_label})`
                    : 'Keep Awake (30 min)'
            );
        }
        if (this._micMuteItem) {
            this._micMuteItem.label.set_text(
                snap.mic_muted ? 'Unmute Microphone' : 'Mute Microphone'
            );
        }
        if (this._privateClipItem) {
            this._privateClipItem.label.set_text(
                snap.clipboard_private ? 'Resume Clipboard Capture' : 'Pause Clipboard (Private Mode)'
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
