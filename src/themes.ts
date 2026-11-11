export interface ThemeMeta {
  id: string;
  name: string;
  hint: string;
  /** 用于主题选择器的三个预览色 */
  swatch: [string, string, string];
}

export const THEMES: ThemeMeta[] = [
  {
    id: "midnight",
    name: "午夜",
    hint: "深空蓝 · 默认",
    swatch: ["#0b0f16", "#4ade80", "#38bdf8"],
  },
  {
    id: "nord",
    name: "极地",
    hint: "冷灰浅色",
    swatch: ["#eef1f6", "#5e81ac", "#2e3440"],
  },
  {
    id: "cyber",
    name: "霓虹",
    hint: "紫夜赛博",
    swatch: ["#0b0514", "#f472b6", "#a78bfa"],
  },
  {
    id: "paper",
    name: "纸白",
    hint: "暖白极简",
    swatch: ["#f7f4ef", "#b45309", "#26221c"],
  },
];

export const applyTheme = (id: string) => {
  document.documentElement.dataset.theme = id;
};
