import { mount } from 'svelte';
import App from './App.svelte';
import { initTouch } from './lib/touch';
import './app.css';

initTouch();
mount(App, { target: document.getElementById('app')! });
