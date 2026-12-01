import '@fontsource/be-vietnam-pro/400.css';
import '@fontsource/be-vietnam-pro/500.css';
import '@fontsource/be-vietnam-pro/600.css';
import '@fontsource/be-vietnam-pro/700.css';
import '@fontsource/geist-sans/400.css';
import '@fontsource/geist-sans/500.css';
import '@fontsource/geist-sans/600.css';
import '@fontsource/geist-sans/700.css';
import '@fontsource/geist-mono/400.css';
import '@fontsource/geist-mono/500.css';
import '@fontsource/geist-mono/600.css';
import 'katex/dist/katex.min.css';
import '@xterm/xterm/css/xterm.css';
import '@/styles/tokens.css';

import { render } from 'solid-js/web';
import { App } from '@/App';

const root = document.getElementById('root');
if (root) {
  render(() => <App />, root);
}
