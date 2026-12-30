'use strict';
'require view';
'require rpc';
'require ui';
'require poll';

var callStatus = rpc.declare({
	object: 'luci.iptv_hub',
	method: 'status',
	expect: {}
});

var callPreview = rpc.declare({
	object: 'luci.iptv_hub',
	method: 'channels_preview',
	expect: {}
});

var callLog = rpc.declare({
	object: 'luci.iptv_hub',
	method: 'log',
	expect: {}
});

var callRefresh = rpc.declare({
	object: 'luci.iptv_hub',
	method: 'refresh',
	expect: {}
});

var callRestart = rpc.declare({
	object: 'luci.iptv_hub',
	method: 'restart',
	expect: {}
});

function badge(text, bg, fg) {
	return E('span', {
		style: 'display:inline-block;padding:2px 8px;border-radius:10px;font-size:12px;font-weight:600;background:' + bg + ';color:' + (fg || '#fff') + ';'
	}, text);
}

function formatUptime(secs) {
	secs = Number(secs || 0);
	var h = Math.floor(secs / 3600);
	var m = Math.floor((secs % 3600) / 60);
	var s = secs % 60;
	if (h > 0) return h + ' 小时 ' + m + ' 分';
	if (m > 0) return m + ' 分 ' + s + ' 秒';
	return s + ' 秒';
}

function renderStatusGrid(st) {
	var h = st.health || null;
	var runBadge;
	if (st.running && h) {
		runBadge = h.refreshing
			? badge('运行中 · 后台测活中...', '#d97706')
			: badge('运行中 (v' + (h.version || '-') + ')', '#16a34a');
	} else if (st.running) {
		runBadge = badge('进程已启动 · 等待监听', '#d97706');
	} else {
		runBadge = badge('未运行', '#dc2626');
	}

	var rawIp = (st.lan_ip || window.location.hostname || '192.168.9.3').replace(/\/.*$/, '');
	var host = rawIp + ':' + (st.port || 8088);
	var baseUrl = 'http://' + host;
	var m3uUrl = baseUrl + '/live.m3u';
	var apiUrl = baseUrl + '/api/channels';

	var aliveSummary = h
		? badge((h.alive_channels || 0) + ' 个活频道 / ' + (h.alive_lines || 0) + ' 条活线', '#2563eb')
		: badge('暂无数据', '#64748b');

	var rows = [
		E('tr', { 'class': 'tr' }, [
			E('td', { 'class': 'td left', style: 'width:22%;font-weight:600' }, '服务状态'),
			E('td', { 'class': 'td left' }, [
				runBadge,
				h ? E('span', { style: 'margin-left:10px;opacity:0.85' }, '已运行: ' + formatUptime(h.uptime_secs)) : ''
			])
		]),
		E('tr', { 'class': 'tr' }, [
			E('td', { 'class': 'td left', style: 'font-weight:600' }, '测活统计'),
			E('td', { 'class': 'td left' }, [
				aliveSummary,
				h ? E('span', { style: 'margin-left:10px;opacity:0.85' },
					'解析 ' + (h.total_parsed || 0) + ' · 探测 ' + (h.total_probed || 0) +
					(h.updated_at ? (' · 上次更新: ' + h.updated_at) : '')) : ''
			])
		]),
		E('tr', { 'class': 'tr' }, [
			E('td', { 'class': 'td left', style: 'font-weight:600' }, '电视客户端网关地址'),
			E('td', { 'class': 'td left', style: 'font-family:monospace;font-weight:600' }, baseUrl)
		]),
		E('tr', { 'class': 'tr' }, [
			E('td', { 'class': 'td left', style: 'font-weight:600' }, '通用 M3U 订阅地址'),
			E('td', { 'class': 'td left', style: 'font-family:monospace' }, [
				E('a', { href: m3uUrl, target: '_blank' }, m3uUrl),
				E('span', { style: 'margin-left:12px;opacity:0.7;font-family:sans-serif;font-size:12px' },
					'（手机/电脑/PotPlayer/Kodi 可直接填入）')
			])
		]),
		E('tr', { 'class': 'tr' }, [
			E('td', { 'class': 'td left', style: 'font-weight:600' }, '极简 JSON 接口'),
			E('td', { 'class': 'td left', style: 'font-family:monospace' }, [
				E('a', { href: apiUrl, target: '_blank' }, apiUrl)
			])
		])
	];

	if (h && h.last_error) {
		rows.push(E('tr', { 'class': 'tr' }, [
			E('td', { 'class': 'td left', style: 'font-weight:600;color:#dc2626' }, '最近告警'),
			E('td', { 'class': 'td left', style: 'color:#dc2626' }, h.last_error)
		]));
	}

	return E('table', { 'class': 'table' }, rows);
}

function renderChannelTable(preview) {
	var list = Array.isArray(preview.channels) ? preview.channels.slice(0, 30) : [];
	var rows = [
		E('tr', { 'class': 'tr table-titles' }, [
			E('th', { 'class': 'th', style: 'width:8%' }, '台号'),
			E('th', { 'class': 'th', style: 'width:28%' }, '频道名称'),
			E('th', { 'class': 'th', style: 'width:20%' }, '分组'),
			E('th', { 'class': 'th', style: 'width:14%' }, '可用线路'),
			E('th', { 'class': 'th', style: 'width:14%' }, '首包延迟'),
			E('th', { 'class': 'th', style: 'width:16%' }, '代理路径')
		])
	];

	if (list.length === 0) {
		rows.push(E('tr', { 'class': 'tr placeholder' }, [
			E('td', { 'class': 'td', colspan: '6', style: 'text-align:center;opacity:0.7;padding:16px' },
				'尚无已验活频道（首次启动测活约需 20-60 秒，请稍候或点击「立即抓取并测活」）。')
		]));
	} else {
		list.forEach(function(ch) {
			var lat = Number(ch.latency_ms || 0);
			var latBg = lat < 800 ? '#16a34a' : (lat < 2000 ? '#d97706' : '#dc2626');
			rows.push(E('tr', { 'class': 'tr' }, [
				E('td', { 'class': 'td' }, '#' + ch.number),
				E('td', { 'class': 'td', style: 'font-weight:600' }, ch.name),
				E('td', { 'class': 'td' }, ch.group),
				E('td', { 'class': 'td' }, (ch.line_count || 1) + ' 条'),
				E('td', { 'class': 'td' }, [ badge(lat + ' ms', latBg) ]),
				E('td', { 'class': 'td', style: 'font-family:monospace;font-size:12px' }, '/stream/' + ch.id)
			]));
		});
	}

	return E('table', { 'class': 'table' }, rows);
}

return view.extend({
	load: function() {
		return Promise.all([ callStatus(), callPreview(), callLog() ]);
	},

	render: function(data) {
		var statusBox = E('div', { id: 'iptv-status-box' }, [ renderStatusGrid(data[0]) ]);
		var previewBox = E('div', { id: 'iptv-preview-box' }, [ renderChannelTable(data[1]) ]);
		var logPre = E('pre', {
			id: 'iptv-log-box',
			style: 'max-height:260px;overflow:auto;padding:12px;border-radius:6px;background:#0f172a;color:#e2e8f0;font-size:12px;line-height:1.5;white-space:pre-wrap;word-break:break-all;'
		}, (data[2] && data[2].log) ? data[2].log : '暂无运行日志。');

		var btnRefresh = E('button', {
			'class': 'btn cbi-button cbi-button-apply',
			click: ui.createHandlerFn(this, function() {
				return callRefresh().then(function(res) {
					if (res && res.started) {
						ui.addNotification(null, E('p', '已触发后台重新拉源与测活，请稍候自动刷新。'), 'info');
					} else {
						ui.addNotification(null, E('p', '未触发：' + ((res && res.reason) || '请检查服务是否已启动')), 'warning');
					}
				});
			})
		}, '立即抓取并测活');

		var btnRestart = E('button', {
			'class': 'btn cbi-button cbi-button-action',
			style: 'margin-left:8px',
			click: ui.createHandlerFn(this, function() {
				return callRestart().then(function() {
					ui.addNotification(null, E('p', '已重启 IPTV 聚合代理服务。'), 'info');
				});
			})
		}, '重启服务');

		poll.add(function() {
			return Promise.all([ callStatus(), callPreview(), callLog() ]).then(function(res) {
				var sb = document.getElementById('iptv-status-box');
				if (sb) {
					sb.innerHTML = '';
					sb.appendChild(renderStatusGrid(res[0]));
				}
				var pb = document.getElementById('iptv-preview-box');
				if (pb) {
					pb.innerHTML = '';
					pb.appendChild(renderChannelTable(res[1]));
				}
				var lb = document.getElementById('iptv-log-box');
				if (lb) {
					lb.textContent = (res[2] && res[2].log) ? res[2].log : '暂无运行日志。';
				}
			});
		}, 5);

		return E('div', { 'class': 'cbi-map' }, [
			E('h2', {}, 'IPTV 聚合代理（Rust 轻量网关）'),
			E('div', { 'class': 'cbi-map-descr' },
				'在路由器后台定时聚合公开直播源并实测筛选活线，通过零拷贝明文 HTTP 代理喂给老旧电视与全屋设备，极大降低电视端内存占用。'),
			E('div', { 'class': 'cbi-section' }, [
				E('div', { style: 'margin-bottom:12px' }, [ btnRefresh, btnRestart ]),
				statusBox
			]),
			E('div', { 'class': 'cbi-section' }, [
				E('h3', {}, '已验活频道预览（前 30 个）'),
				previewBox
			]),
			E('div', { 'class': 'cbi-section' }, [
				E('h3', {}, '运行日志（logread）'),
				logPre
			])
		]);
	},

	handleSaveApply: null,
	handleSave: null,
	handleReset: null
});
