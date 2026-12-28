import './app.css';
import { mount } from 'svelte';
import App from './App.svelte';
import { app } from './lib/state/app.svelte.ts';

app.start();
mount(App, { target: document.getElementById('app')! });
