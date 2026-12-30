import './app.css';
import { mount } from 'svelte';
import App from './App.svelte';
import Own from './Own.svelte';
import { app } from './lib/state/app.svelte.ts';
import { partOf } from './lib/state/windows.svelte.ts';

app.start();
const target = document.getElementById('app')!;
const part = partOf(location.search);
if (part) mount(Own, { target, props: { part } });
else mount(App, { target });
