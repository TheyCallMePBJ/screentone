import { mount } from 'svelte';
import App from './App.svelte';
import { scheduleAppUpdateCheck } from './lib/appupdate.svelte';
import { initErrorReporting } from './lib/notices.svelte';
import { initTouch } from './lib/touch';
import './app.css';

initErrorReporting();
initTouch();
mount(App, { target: document.getElementById('app')! });
scheduleAppUpdateCheck();
