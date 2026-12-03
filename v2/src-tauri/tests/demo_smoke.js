(async () => {
  if (window.__demoSelfTest) return;
  window.__demoSelfTest = true;
  const invoke = (command, args = {}) => window.__TAURI_INTERNALS__.invoke(command, args);
  async function waitFor(read) {
    const deadline = Date.now() + (window.__testStage ? 15000 : 75000);
    while (Date.now() < deadline) {
      const result = await read();
      if (result) return result;
      await new Promise(resolve => setTimeout(resolve, 150));
    }
    throw Error('Timed out at '+(window.__testStage || 'demo startup')+'; visibility='+document.visibilityState);
  }
  try {
    await waitFor(() => document.querySelector('.shell-controls'));
    await invoke('acceptance_report', {result:{event:'ready'}});
    let world;
    if (window.__P18_PHASE__ === 'open') {
      const young = await waitFor(() => document.querySelector('input[value="GENESIS"]'));
      young.click();
      const create = await waitFor(() => [...document.querySelectorAll('button')].find(b => !b.disabled && b.textContent.trim() === 'Create World'));
      create.click();
      world = await waitFor(() => invoke('world_summary'));
      const page = await invoke('financial_markets',{worldId:world.world_id,request:{kind:'All',search:'',region:'',group:'',sort:'ticker',descending:false,offset:0}});
      if (!page.rows.length) throw Error('No market instruments');
      {
        const charts = new Map();
        window.__KM_P45_CHART__ = (host, chart) => charts.set(host, chart);
        window.__testStage = 'forex';
        const forex = await waitFor(() => [...document.querySelectorAll('.side-nav button')].find(b => /forex/i.test([b.title,b.textContent,b.getAttribute('aria-label')].join(' '))));
        forex.click();
        window.__testStage = 'search';
        const search = await waitFor(() => document.querySelector('input[aria-label="Search FX"]'));
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(search,'ARS');
        search.dispatchEvent(new Event('input',{bubbles:true}));
        window.__testStage = 'row';
        const row = await waitFor(() => [...document.querySelectorAll('.forex-table tbody tr')].find(r => /ARS\s*\/\s*G(L)?D/i.test(r.textContent)));
        row.click();
        window.__testStage = 'panel';
        const panel = await waitFor(() => document.querySelector('.forex-directory .secondary-detail'));
        async function advance(label) {
          const previous = await invoke('world_summary');
          const button = await waitFor(() => [...document.querySelectorAll('.shell-controls button')].find(b => !b.disabled && b.textContent.trim() === label));
          button.click();
          await waitFor(async () => (await invoke('world_summary')).step > previous.step);
        }
        window.__testStage = 'first recorded day';
        await advance('+1 Day');
        const previewChart = () => [...charts].find(([h,c])=>panel.contains(h) && !c.isDisposed() && c.getOption()?.series?.length);
        window.__testStage = '[host,chart]';
        const [host,chart] = await waitFor(previewChart);
        const measure = () => ({panel:panel.getBoundingClientRect().width,chart:chart.getWidth(),instrument:host.closest('[data-instrument]')?.dataset.instrument});
        const first = measure();
        const canvas = host.querySelector('canvas');
        for (let tick=0;tick<2;tick++) {
          window.__testStage = 'FX refresh '+tick;
          await advance('+1 Hour');
          const updated = await invoke('world_summary');
          await waitFor(() => host.closest('[data-world-day]')?.dataset.worldDay === String(updated.step));
          if (previewChart()?.[1] !== chart || !canvas || host.querySelector('canvas') !== canvas) throw Error('FX canvas replaced on refresh');
        }
        const originalWidth = panel.style.width;
        panel.style.width = Math.floor(first.panel * 0.8)+'px';
        await waitFor(()=>Math.abs(chart.getWidth()-first.chart)>5);
        window.__testStage = 'resized';
        const resized = measure();
        panel.style.width = originalWidth;
        await waitFor(()=>Math.abs(chart.getWidth()-first.chart)<3);
        window.__fxResult = {first,resized,sameInstance:previewChart()?.[1]===chart,refreshes:2};
        if ([first,resized].some(g => g.chart < g.panel - 72 || g.chart > g.panel + 1)) throw Error('FX geometry '+JSON.stringify(window.__fxResult));
      }
      world = await invoke('world_summary');
      await invoke('save_world',{worldId:world.world_id});
    } else {
      world = await invoke('load_world');
    }
    if (world.step !== 26 || !world.counts.companies) throw Error('Unexpected world state');
    await invoke('acceptance_report',{result:{passed:true,fx:window.__fxResult,worldId:world.world_id,step:world.step,countries:world.counts.countries,companies:world.counts.companies}});
  } catch (error) {
    await invoke('acceptance_report',{result:{passed:false,error:String(error)}});
  }
})();
