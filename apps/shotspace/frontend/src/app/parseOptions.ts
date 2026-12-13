export const parseOptionsByType = {
  number: ['分段取值', '正则提取', '第几个数字', '整段文本'],
  text: ['整段文本', '正则提取', '分段取值', '关键词匹配'],
  boolean: ['包含', '等于', '正则', '非空'],
} as const;
