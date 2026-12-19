import { createSystem, defaultConfig, defineConfig } from '@chakra-ui/react';

const serif =
  '"Noto Serif SC", "Source Han Serif SC", "Songti SC", "STSong", serif';
const sans =
  '"Noto Sans SC", "Source Han Sans SC", "Microsoft YaHei", "PingFang SC", sans-serif';
const mono = '"JetBrains Mono", "Cascadia Mono", "Consolas", monospace';

const config = defineConfig({
  globalCss: {
    'html, body, #root': {
      height: '100%',
    },
    'html, body': {
      bg: '#0C0F0E',
      color: '#EDE9DF',
    },
    body: {
      margin: 0,
      minHeight: '100vh',
      fontFamily: sans,
      overflow: 'hidden',
    },
    'button, input, textarea': {
      fontFamily: 'inherit',
    },
    '*::selection': {
      background: '#C8A469',
      color: '#0C0F0E',
    },
    '::-webkit-scrollbar': {
      width: '8px',
      height: '8px',
    },
    '::-webkit-scrollbar-track': {
      background: '#121716',
    },
    '::-webkit-scrollbar-thumb': {
      background: '#28322E',
      borderRadius: '0',
    },
    '::-webkit-scrollbar-thumb:hover': {
      background: '#8B7243',
    },
  },
  theme: {
    breakpoints: {
      sm: '480px',
      md: '900px',
      lg: '1440px',
      xl: '1600px',
      '2xl': '1920px',
    },
    tokens: {
      colors: {
        ink: { value: '#0C0F0E' },
        inkRaise: { value: '#121716' },
        panel: { value: '#161C1A' },
        panelHi: { value: '#1C2421' },
        line: { value: '#28322E' },
        lineSoft: { value: '#1B2320' },
        rowLine: { value: '#1B2320' },
        textMain: { value: '#EDE9DF' },
        textSub: { value: '#A6AEA7' },
        textFaint: { value: '#6F7972' },
        gold: { value: '#C8A469' },
        goldDim: { value: '#8B7243' },
        goldWash: { value: '#201B11' },
        jade: { value: '#78B492' },
        jadeWash: { value: '#122019' },
        amber: { value: '#D2A055' },
        amberWash: { value: '#221A0F' },
        red: { value: '#C75841' },
        redWash: { value: '#241411' },
        blue: { value: '#6E8FB8' },
        blueWash: { value: '#131A22' },
      },
      fonts: {
        heading: { value: serif },
        body: { value: sans },
        mono: { value: mono },
      },
      fontSizes: {
        '2xs': { value: '8.5px' },
        xs: { value: '9.5px' },
        sm: { value: '10.5px' },
        md: { value: '11.5px' },
        lg: { value: '12.5px' },
      },
      letterSpacings: {
        eyebrow: { value: '0.2em' },
        brand: { value: '0.14em' },
      },
    },
    semanticTokens: {
      colors: {
        'fg.default': { value: '{colors.textMain}' },
        'fg.muted': { value: '{colors.textSub}' },
        'fg.subtle': { value: '{colors.textFaint}' },
        'bg.default': { value: '{colors.ink}' },
        'bg.panel': { value: '{colors.panel}' },
        'border.default': { value: '{colors.line}' },
      },
    },
  },
});

export const system = createSystem(defaultConfig, config);
