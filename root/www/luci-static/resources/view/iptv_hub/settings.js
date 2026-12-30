'use strict';
'require view';
'require form';

return view.extend({
	render: function() {
		var m, s, o;

		m = new form.Map('iptv_hub', '源与代理设置',
			'保存并应用后会自动重载 iptv-hub 后台守护进程。');

		s = m.section(form.NamedSection, 'global', 'global', '基础与网络设置');
		s.addremove = false;

		o = s.option(form.Flag, 'enabled', '启用服务');
		o.rmempty = false;
		o.default = '1';

		o = s.option(form.Value, 'listen_addr', '监听地址');
		o.default = '0.0.0.0';
		o.placeholder = '0.0.0.0';

		o = s.option(form.Value, 'port', '监听端口');
		o.datatype = 'port';
		o.default = '8088';

		o = s.option(form.ListValue, 'preset', '内置公开源预设');
		o.value('recommended', '推荐：国内 IPv4 + 港台日韩 + 国际精选');
		o.value('cn_ipv4', '国内纯净 IPv4（央视 / 卫视 / 地方）');
		o.value('overseas', '海外全量（港台 / 日韩 / 英美 / 全球华语）');
		o.value('custom_only', '仅使用下方自定义订阅链接');
		o.default = 'recommended';

		o = s.option(form.TextValue, 'custom_urls', '自定义 M3U / TXT 订阅链接',
			'支持多个链接（逗号或换行分隔），可用于接入自定义源或未来本地运营商组播 HTTP 源。');
		o.rows = 3;
		o.placeholder = 'http://example.com/my.m3u';
		o.optional = true;

		o = s.option(form.Flag, 'filter_ipv6', '自动过滤纯 IPv6 源',
			'当前旁路由/内网无公网 IPv6 时强烈建议开启，避免无效探测超时。');
		o.rmempty = false;
		o.default = '1';

		o = s.option(form.Value, 'refresh_minutes', '定时刷新与测活间隔（分钟）',
			'默认 360 分钟（6 小时）；填 0 关闭定时刷新。');
		o.datatype = 'uinteger';
		o.default = '360';

		o = s.option(form.Value, 'probe_concurrency', '测活并发数',
			'N1 建议保持 8~16 之间，温和不占旁路由网络资源。');
		o.datatype = 'range(1,32)';
		o.default = '10';

		o = s.option(form.Value, 'probe_timeout_ms', '单条线路探测超时（毫秒）');
		o.datatype = 'range(1500,15000)';
		o.default = '4500';

		o = s.option(form.Value, 'max_channels', '单轮最多探测频道数（0 表示不限）',
			'默认 400 个即可覆盖全部主流央视/卫视/港台精选，且测活在 30~60 秒内完成。');
		o.datatype = 'uinteger';
		o.default = '400';

		o = s.option(form.Value, 'max_lines_per_channel', '每台保留最快活线数量');
		o.datatype = 'range(1,5)';
		o.default = '2';

		o = s.option(form.Value, 'user_agent', '上游拉流 User-Agent');
		o.default = 'okhttp/4.12.0';

		return m.render();
	}
});
