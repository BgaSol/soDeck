import { themes } from './theme';
import type { Snapshot } from './core';
import type { GeneralSettingsState } from './general-settings';
import { button as b, escape as e, icon } from './ui';
import appIcon from '../src-tauri/icons/icon.png';
import {ht,t,locale} from './localization.ts';

const builtinSections = [
  { id: 'general', title:'通用', icon: 'settings' },
  { id: 'about', title:'应用与数据', icon: 'info' },
] as const;
type BuiltinSection = typeof builtinSections[number]['id'];
export type SettingsSection = BuiltinSection | 'components';
export function isBuiltinSettingsSection(value: string): value is BuiltinSection {
  return builtinSections.some(section => section.id === value);
}
export function settingsNavigation(section: SettingsSection | null, componentNavigation: string) {
  return builtinSections.map(({ id, title, icon: symbol }, index) =>
    `${index ? componentNavigation : ''}<li>${b('section', `<span>${e(t('settings.'+id,{},title))}</span>`, symbol, 'console-settings-item', `id="settings-nav-${id}" data-id="${id}" aria-current="${id === section ? 'page' : 'false'}"`)}</li>`,
  ).join('');
}
export function settings(s: Snapshot, section: SettingsSection, state?: GeneralSettingsState) {
  return `<section class="settings-page" data-scroll="settings" data-settings-section="${section}" ${section === 'components' ? 'id="component-settings-page"' : ''}>${section === 'components' ? '' : section === 'general' ? general(s, state!) : about(s)}</section>`;
}
function feedback(id: string, text: string, error = false) {
  return `<div id="${id}" role="status" aria-live="polite" class="hint settings-field-feedback ${error ? 'error-text' : ''}">${e(text)}</div>`;
}
function general(s: Snapshot, { theme, weather, close, startup,language }: GeneralSettingsState) {
  const state=locale(),languageName=state.language==='zh-CN'?t("settings.views.label",{},"简体中文"):'English';
  const languageFeedback=language.saving?t('settings.language.saving'):language.error?t('settings.language.failed',{language:languageName,error:language.error}):language.saved?t('settings.language.saved'):t('settings.language.ready');
  const languageSection=`<section class="general-settings-group" aria-labelledby="general-language"><h3 id="general-language" class="field-title"><label for="language-preference">${e(t('settings.language.label'))}</label></h3><div class="setting-row"><select id="language-preference" aria-describedby="language-system language-feedback" ${language.saving?'disabled':''}>${[['system',t('settings.language.system')],['zh-CN',t("settings.views.label",{},"简体中文")],['en','English']].map(([id,label])=>`<option value="${id}" ${(language.requested??state.preference)===id?'selected':''}>${e(label)}</option>`).join('')}</select><p id="language-system">${e(state.preference==='system'?state.systemFallback?t('settings.language.'+state.systemFallback):t('settings.language.current',{language:languageName}):'')}</p></div>${feedback('language-feedback',languageFeedback,!!language.error)}<p class="hint">${e(t('settings.language.plugins'))}</p></section>`;
  const weatherStatus=s.weather?.cacheProblem ? t('settings.weather.'+s.weather.cacheProblem) : s.weather?.enabled && ['fetching','stale','unavailable'].includes(s.weather.status) ? t('settings.weather.'+s.weather.status) : '';
  const selectedTheme = theme.requested ?? s.preferences.theme;
  const closeBehavior = close.requested ?? s.preferences.closeBehavior ?? 'background';
  const startupDisabled = startup.reading || startup.saving || !startup.status || ['unknown', 'unavailable'].includes(startup.status.state);
  const startupError = startup.error || startup.readError;
  const startupText = startup.saving ? t("settings.views.saving.startup.settings",{},"正在保存启动设置…") : startup.reading ? t("settings.views.reading.startup.settings",{},"正在读取启动设置…") : startupError || startup.status?.reason || startup.feedback;
  const description = s.os === 'linux' ? t("settings.views.start.minimized.after.system.login.return.using.the",{},"登录系统后自动最小化运行，可从任务栏或窗口切换返回。") : s.os === 'macos' ? t("settings.views.start.in.the.menu.bar.after.system.login",{},"登录系统后自动在菜单栏运行，不打开主窗口。") : t("settings.views.start.in.the.system.tray.after.login.without",{},"登录系统后自动在托盘运行，不打开主窗口。");
  const closeDescription = s.os === 'linux' ? t("settings.views.minimize.on.close.and.keep.the.window.switcher",{},"关闭后最小化，保留窗口切换入口。") : s.os === 'macos' ? t("settings.views.connections.and.tasks.continue.after.closing.if.no",{},"关闭后保留连接和任务；没有其他工作窗口时，仅在屏幕顶部菜单栏保留入口。可从菜单栏重新打开或退出。") : t("settings.views.hide.to.the.system.tray.existing.connections.and",{},"关闭后隐藏到托盘，已有连接和任务继续运行。");
  return `<div class="section-heading"><div><h2>${ht("settings.views.general",{},"通用")}</h2><p>${ht("settings.views.appearance.startup.and.window.preferences.changes.save.immediately",{},"应用外观、启动与窗口偏好。更改后立即保存。")}</p></div></div>
    ${languageSection}
    <section class="general-settings-group" aria-labelledby="general-appearance"><h3 id="general-appearance" class="field-title">${ht("settings.views.appearance",{},"外观")}</h3><div class="themes" aria-describedby="theme-feedback">${[['system', t("settings.views.follow.system",{},"跟随系统")], ...themes.map(theme => [theme.id, t('theme.'+theme.id,{},theme.name)])].map(([id, label]) =>
      `<button id="theme-${id}" data-action="theme" data-id="${id}" aria-pressed="${selectedTheme === id}" aria-describedby="theme-feedback" class="theme-option ${selectedTheme === id ? 'selected' : ''}" ${theme.saving ? 'disabled' : ''}><div class="theme-preview ${id}"><i></i><div><span></span><span></span></div></div><span>${label}</span>${selectedTheme === id ? icon('check') : ''}</button>`,
    ).join('')}</div>${feedback('theme-feedback', theme.saving ? t("settings.views.saving.theme",{},"正在保存主题…") : theme.error || t("settings.views.applies.immediately.and.is.kept.when.you.reopen",{},"立即生效，重新打开应用后保留。"), !!theme.error)}
    <div class="setting-row" data-setting-type="boolean"><div><label for="weather-ambience">${ht('settings.weather.label')}</label><p id="weather-ambience-description">${ht('settings.weather.description')}</p></div><label class="setting-switch"><input id="weather-ambience" type="checkbox" role="switch" aria-describedby="weather-ambience-description weather-ambience-feedback" ${(weather.requested??s.weather?.enabled??s.preferences.weatherAmbienceEnabled??false)?'checked':''} ${weather.saving?'disabled':''}><span aria-hidden="true"></span></label></div>${feedback('weather-ambience-feedback',weather.saving?t('settings.weather.saving'):weather.error||weatherStatus,!!weather.error)}<p class="hint">${ht('settings.weather.privacy')}</p><p class="hint weather-attribution">${ht('settings.weather.source')} <a data-update-link href="https://open-meteo.com/">Open-Meteo</a> · ${ht('settings.weather.location')} <a data-update-link href="https://ipwhois.io/">ipwho.is</a></p></section>
    <section class="general-settings-group" aria-labelledby="general-startup"><h3 id="general-startup" class="field-title">${ht("settings.views.startup.windows",{},"启动与窗口")}</h3>
    <div class="setting-row" data-setting-type="boolean"><div><label for="login-startup">${ht("settings.views.start.in.the.system.tray.at.login",{},"开机启动并驻留托盘")}</label><p id="login-startup-description">${description}</p></div><label class="setting-switch"><input id="login-startup" type="checkbox" role="switch" aria-describedby="login-startup-description login-startup-feedback" ${(startup.saving ? startup.requested : startup.status?.enabled) ? 'checked' : ''} ${startupDisabled ? 'disabled' : ''}><span aria-hidden="true"></span></label></div>
    ${feedback('login-startup-feedback', startupText, !!startupError)}${!startup.reading && !startup.saving && (startupError || startup.status?.state === 'unknown') ? b('login-startup-retry', t("settings.views.read.again",{},"重新读取"), undefined, 'quiet') : ''}${s.os === 'macos' && !startup.reading && !startup.saving && startup.status?.state === 'stale' ? b('login-startup-update', t("settings.views.update.login.item",{},"更新登录项"), undefined, 'quiet') : ''}
    <div class="setting-row"><label for="close-behavior">${ht("settings.views.when.closing.the.main.window",{},"关闭主窗口时")}</label><select id="close-behavior" aria-describedby="close-behavior-description close-behavior-feedback" ${close.saving ? 'disabled' : ''}><option value="background" ${closeBehavior === 'background' ? 'selected' : ''}>${ht("settings.views.keep.running.in.the.background.recommended",{},"在后台继续运行（推荐）")}</option><option value="exit" ${closeBehavior === 'exit' ? 'selected' : ''}>${ht("settings.views.quit.application",{},"退出应用")}</option></select><p id="close-behavior-description">${ht("settings.views.choose.quit.sodeck.from.the.tray.menu.to",{value12:(closeDescription)},"{value12} 从托盘菜单选择“退出 SoDeck”可结束应用。")}</p></div>${feedback('close-behavior-feedback', close.saving ? t("settings.views.saving.window.settings",{},"正在保存窗口设置…") : close.error, !!close.error)}</section>`;
}
const pair = (name: string, value: unknown) => `<div class="pair"><dt>${name}</dt><dd>${e(value)}</dd></div>`;
function about(s: Snapshot) {
  return `<div class="section-heading"><div><h2>${ht("settings.views.application.data",{},"应用与数据")}</h2><p>${ht("settings.views.application.information.and.local.data.locations",{},"应用信息和本地数据位置。")}</p></div></div><div class="about-brand"><img class="about-brand-icon" src="${appIcon}" alt="" width="48" height="48"><div><h3>SoDeck</h3><p>${ht("settings.views.remote.server.workbench.for.operators",{},"面向运维的远程服务器工作台")}</p></div></div><dl>${pair(t("settings.views.application.version",{},"应用版本"), s.version)}${pair(t("settings.views.build.target",{},"构建目标"), s.target)}${pair(t("settings.views.data.directory",{},"数据目录"), s.dataDirectory)}${pair(t("settings.views.log.directory",{},"日志目录"), s.logDirectory)}</dl><div class="actions">${b('usage-help', t("settings.views.help",{},"使用帮助"), 'info')}${b('copy-data', t("settings.views.copy.data.path",{},"复制数据路径"), 'copy')}${b('copy-logs', t("settings.views.copy.log.path",{},"复制日志路径"), 'copy', 'quiet')}</div><p class="hint">${ht("settings.views.plugin.files.stay.in.the.external.directory.you",{},"插件文件保留在你选择的外部目录。卸载或覆盖安装核心不会主动清理这些数据。")}</p>`;
}
