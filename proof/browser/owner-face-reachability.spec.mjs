import { readFile } from 'node:fs/promises';
import { expect, test } from '@playwright/test';

// Deterministic renderer conformance; source-backed owner proof is retained by
// todo-owner-browser's first-add entrance, not this callback fixture.
const view = {body_id:'fixture/body',face_id:'fixture/face',face_revision:1,show_id:'fixture/show',
  show_state:'prepared',interactions_admitted:false,subjects:[],relationships:[],
  actions:[{identity:'fixture/add',target:'fixture/list',name:'Add item',availability:'available',
    disclosure:'CurrentAction',arguments:[{name:'text',value_name:'Item text',value_kind:'value/text',maximum_bytes:64,choices:[]}]}]};
for (const attack of ['none','available','misleading-input-aria','empty-input-aria','input-aria-labelledby','misleading-button','misleading-input','hidden','transparent','inert','clipped','pseudo','unnamed','overflow','aria-hidden','role','tabindex','positive-tabindex','argument-role','argument-tabindex','scale','disabled','aria-disabled','aria-label','aria-labelledby','read-only','read-only-forged-enabled','prepared-forged-enabled']) {
  test(`generic renderer checks named reachable action before Show acknowledgement (${attack})`, async ({page}) => {
    await page.goto('/proof/browser/signal-dom-host.test.html');
    const result = await page.evaluate(async ({view,attack}) => {
      await import('/targets/browser/handbook/owner-face-component.mjs');
      const {assertOwnerFaceReachability} = await import('/targets/browser/handbook/owner-face-reachability.mjs');
      const element = document.createElement('conduit-owner-face');
      document.body.replaceChildren(element);
      if (['available','disabled','aria-disabled','aria-label','aria-labelledby'].includes(attack)) {
        view={...view,show_state:'available',interactions_admitted:true};
      }
      if (attack.startsWith('read-only')) view={...view,show_state:'available',interactions_admitted:false};
      element.show(view,{invoke:async()=>{throw new Error('preparation cannot invoke');}});
      if (attack==='hidden') element.hidden=true;
      if (attack==='transparent') element.style.opacity='0';
      if (attack==='inert') element.inert=true;
      if (attack==='aria-hidden') element.setAttribute('aria-hidden','true');
      if (attack==='scale') {element.style.display='block';element.style.transform='scale(0)';}
      if (attack==='overflow') {element.style.display='block';element.style.overflow='hidden';element.style.height='1px';}
      if (attack==='clipped') element.style.clipPath='inset(100%)';
      const button=element.shadowRoot.querySelector('button');
      if (attack==='pseudo') {const pseudo=document.createElement('div');pseudo.textContent=button.textContent;pseudo.tabIndex=0;button.replaceWith(pseudo);}
      if (attack==='unnamed') button.textContent='';
      if (attack==='misleading-button') button.textContent='Delete every item';
      if (attack==='misleading-input') element.shadowRoot.querySelector('label').firstChild.textContent='Secret password';
      const argument = element.shadowRoot.querySelector('input,select');
      if (attack==='misleading-input-aria') argument.setAttribute('aria-label','Secret password');
      if (attack==='empty-input-aria') argument.setAttribute('aria-label','');
      if (attack==='input-aria-labelledby') argument.setAttribute('aria-labelledby','forged-name');
      if (attack==='role') button.setAttribute('role','presentation');
      if (attack==='tabindex') button.tabIndex=-1;
      if (attack==='positive-tabindex') button.tabIndex=2;
      if (attack==='argument-role') argument.setAttribute('role','checkbox');
      if (attack==='argument-tabindex') argument.tabIndex=1;
      if (attack==='disabled') button.disabled=true;
      if (attack.endsWith('forged-enabled')) button.disabled=false;
      if (attack==='aria-disabled') button.setAttribute('aria-disabled','true');
      if (attack==='aria-label') button.setAttribute('aria-label','Start a different action');
      if (attack==='aria-labelledby') button.setAttribute('aria-labelledby','forged-name');
      try {assertOwnerFaceReachability(element,view);return {admitted:true};}
      catch(error) {return {admitted:false,code:error.code};}
    },{view,attack});
    expect(result).toEqual(['none','available','read-only'].includes(attack)?{admitted:true}:{admitted:false,code:'RendererActionInaccessible'});
  });
}

for (const [property, value] of [['filter', 'opacity(0)'], ['maskImage', 'linear-gradient(transparent, transparent)']]) {
  test(`owner preparation refuses concealed controls through a shadow host ancestor (${property})`, async ({ page }) => {
    await page.goto('/proof/browser/signal-dom-host.test.html');
    const result = await page.evaluate(async ({ view, property, value }) => {
      await import('/targets/browser/handbook/owner-face-component.mjs');
      const { assertOwnerFaceReachability } = await import('/targets/browser/handbook/owner-face-reachability.mjs');
      const element = document.createElement('conduit-owner-face');
      const wrapper = document.createElement('section');
      document.body.replaceChildren(wrapper);
      wrapper.append(element);
      element.show(view, { invoke: async () => { throw new Error('preparation cannot invoke'); } });
      assertOwnerFaceReachability(element, view);
      wrapper.style[property] = value;
      try { assertOwnerFaceReachability(element, view); }
      catch (error) { return error.code; }
      return 'admitted';
    }, { view, property, value });
    expect(result).toBe('RendererActionInaccessible');
  });
}

for (const attack of ['none','source-explanation','misleading-radio','hidden-label','hidden-input','aria-label']) {
  test(`production CSS native radio keeps a certified visible named label (${attack})`, async ({page}) => {
    await page.goto('/proof/browser/signal-dom-host.test.html');
    const result=await page.evaluate(async ({base,attack})=>{
      await import('/targets/browser/handbook/owner-face-component.mjs');
      const {assertOwnerFaceReachability}=await import('/targets/browser/handbook/owner-face-reachability.mjs');
      const subject=(identity,name)=>({identity,name,role:'Info',disclosure:'Primary',text:[],properties:[],
        unmodeled_property_count:0,values:[]});
      const choices={...base,show_state:'available',interactions_admitted:true,
        subjects:[{...subject('group','Mode'),semantic_role:'conduit.face/choice-group@1',choice_multiplicity:'exclusive'},
          ...[0,1].map(index=>({...subject(`option/${index}`,`Mode ${index}`),flags:[{name:'selected',value:index===0}]}))],
        relationships:[0,1].map(index=>({kind:'Contains',source:'group',target:`option/${index}`})),
        actions:[0,1].map(index=>({identity:`select/${index}`,target:`option/${index}`,name:`Select ${index}`,
          availability:'available',disclosure:'CurrentAction',arguments:[]}))};
      if(attack==='source-explanation') choices.actions.forEach(action=>{action.explanation='Use this mode';});
      const element=document.createElement('conduit-owner-face');document.body.replaceChildren(element);
      element.show(choices,{invoke:async()=>{}});
      const look=element.shadowRoot.querySelector('link');
      if(!look.sheet) await new Promise((resolve,reject)=>{look.addEventListener('load',resolve,{once:true});look.addEventListener('error',reject,{once:true});});
      const input=element.shadowRoot.querySelector('input[type=radio]');
      if(attack==='misleading-radio') input.labels[0].querySelector('span').textContent='Destroy everything';
      if(attack==='hidden-label') input.labels[0].style.opacity='0';
      if(attack==='hidden-input') input.hidden=true;
      if(attack==='aria-label') input.setAttribute('aria-label','Misleading action');
      try {assertOwnerFaceReachability(element,choices);return {admitted:true,opacity:getComputedStyle(input).opacity};}
      catch(error) {return {admitted:false,code:error.code};}
    },{base:view,attack});
    expect(result).toEqual(['none','source-explanation'].includes(attack)?{admitted:true,opacity:'0'}:{admitted:false,code:'RendererActionInaccessible'});
    if(attack==='none') await expect(page.getByRole('radio',{name:'Mode 1',exact:true})).toBeEnabled();
  });
}

for (const corruptDependency of [false,true]) {
  test(`production package loader admits the actual owner module graph (${corruptDependency?'mismatched':'current'})`, async ({page}) => {
    const template=JSON.parse(await readFile('targets/browser/handbook/handbook.application.template.json','utf8'));
    const needed = new Set();
    const visit = role => {
      if (needed.has(role)) return;
      const resource = template.resources.find(resource => resource.role === role);
      expect(resource?.kind).toBe('module');
      needed.add(role);
      for (const dependency of resource.dependencies ?? []) visit(dependency.role);
    };
    visit('owner-participation');
    const modules=await Promise.all([...needed].map(async role=>{
      const resource=template.resources.find(resource=>resource.role===role);
      let source=await readFile(`targets/browser/handbook/${resource.source ?? resource.path}`,'utf8');
      if(corruptDependency && role==='owner-participation') source=source.replace('"./owner-face-reachability.mjs"',"'./owner-face-reachability.mjs'");
      return {...resource,source};
    }));
    await page.goto('/proof/browser/signal-dom-host.test.html');
    await page.evaluate(async modules=>{
      document.body.innerHTML='<main id="workspace"></main>';
      const meta=document.createElement('meta');meta.name='conduit-application-package';meta.content='/fixture-owner-application.json';document.head.append(meta);
      const encoder=new TextEncoder();
      const hash=async bytes=>'sha256:'+Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256',bytes)),byte=>byte.toString(16).padStart(2,'0')).join('');
      // Only package module admission is exercised; no SDK Host/Body is invented.
      const entry='import "./owner-participation.mjs"; export async function startApplication(){document.querySelector("#workspace").textContent="Owner modules admitted";}';
      const definitions=[{role:'application-module',kind:'module',path:'entry.mjs',source:entry,
        dependencies:[{role:'owner-participation',specifier:'./owner-participation.mjs'}]},...modules,
        {role:'runtime',kind:'wasm',path:'runtime.wasm',source:'unused fixture envelope'}];
      const resources=[],bodies=new Map();
      for(const definition of definitions){const bytes=encoder.encode(definition.source);bodies.set(definition.path,bytes);
        resources.push({role:definition.role,kind:definition.kind,path:definition.path,maximum_bytes:bytes.length,
          sha256:await hash(bytes),dependencies:definition.dependencies??[]});}
      const manifest={schema:'conduit.browser/application-package@1',application_id:'fixture/owner-module-admission',
        state_compatibility:{identity:'fixture/owner-module-state',version:1},host_implementations:['browser/indexeddb@1'],resources};
      const lines=['conduit.browser/application-package-content@1','application\0'+manifest.application_id,
        'state\0'+manifest.state_compatibility.identity+'\0'+1,'host-implementation\0browser/indexeddb@1'];
      for(const resource of resources) lines.push('resource\0'+[resource.role,resource.kind,resource.path,resource.maximum_bytes,
        resource.sha256,resource.dependencies.map(dep=>dep.role+'='+dep.specifier).join(',')].join('\0'));
      manifest.package_digest=await hash(encoder.encode(lines.join('\n')+'\n'));
      globalThis.fetch=async url=>new Response(String(url).endsWith('/fixture-owner-application.json')?JSON.stringify(manifest):bodies.get(new URL(url).pathname.split('/').at(-1)));
      await import('/targets/browser/host/assets/browser-application-loader.mjs');
    },modules);
    await expect(page.locator('#workspace')).toHaveText(corruptDependency
      ?'application module owner-participation did not use its declared dependency':'Owner modules admitted');
  });
}

for (const scope of ['none', 'shadow', 'document', 'pointer-transparent']) {
  test(`offered controls refuse pointer occlusion before acknowledgement and activation (${scope})`, async ({ page }) => {
    await page.goto('/proof/browser/signal-dom-host.test.html');
    const active = { ...view, show_state: 'available', interactions_admitted: true };
    await page.evaluate(async ({ view, scope }) => {
      await import('/targets/browser/handbook/owner-face-component.mjs');
      const { assertOwnerFaceReachability } = await import('/targets/browser/handbook/owner-face-reachability.mjs');
      const element = document.createElement('conduit-owner-face');
      document.body.replaceChildren(element); globalThis.calls = [];
      element.show(view, { invoke: async call => globalThis.calls.push(call) });
      const link = element.shadowRoot.querySelector('link');
      if (!link.sheet) await new Promise((resolve, reject) => {
        link.addEventListener('load', resolve, { once: true });
        link.addEventListener('error', reject, { once: true });
      });
      assertOwnerFaceReachability(element, view);
      const button = element.shadowRoot.querySelector('button');
      if (scope !== 'none') {
        const bounds = button.getBoundingClientRect();
        const blocker = document.createElement('div'); blocker.id = 'pointer-blocker';
        blocker.textContent = 'Decorative overlay';
        blocker.style.cssText = `position:fixed;left:${bounds.left}px;top:${bounds.top}px;width:${bounds.width}px;height:${bounds.height}px;z-index:2147483647;background:white;color:black;pointer-events:${scope === 'pointer-transparent' ? 'none' : 'auto'}`;
        (scope === 'shadow' ? element.shadowRoot : document.body).append(blocker);
      }
      globalThis.occlusion = { element, view, assertOwnerFaceReachability };
    }, { view: active, scope });
    const blocked = ['shadow', 'document'].includes(scope);
    const admission = await page.evaluate(() => {
      const { element, view, assertOwnerFaceReachability } = globalThis.occlusion;
      try { assertOwnerFaceReachability(element, view); return 'admitted'; }
      catch (error) { return error.code; }
    });
    expect(admission).toBe(blocked ? 'RendererActionInaccessible' : 'admitted');
    const button = page.locator('conduit-owner-face').getByRole('button', { name: 'Add item', exact: true });
    await page.locator('conduit-owner-face').getByRole('textbox', { name: 'Item text', exact: true }).fill('Bounded draft');
    await button.focus();
    await page.keyboard.press('Enter');
    expect(await page.evaluate(() => globalThis.calls.length)).toBe(blocked ? 0 : 1);
    if (blocked) {
      // Synthetic events are an adversarial check, never trusted enactment.
      await button.evaluate(node => node.form.requestSubmit());
      expect(await page.evaluate(() => globalThis.calls.length)).toBe(0);
      await page.evaluate(() => {
        const { element, view, assertOwnerFaceReachability } = globalThis.occlusion;
        (element.shadowRoot.querySelector('#pointer-blocker') ?? document.querySelector('#pointer-blocker')).remove();
        assertOwnerFaceReachability(element, view);
      });
      await button.click();
      expect(await page.evaluate(() => globalThis.calls.length)).toBe(1);
    }
    const calls = await page.evaluate(() => globalThis.calls);
    expect(calls[0]).toEqual({ view: active, action: active.actions[0], arguments: [{ name: 'text', value: 'Bounded draft' }] });
  });
}

for (const behavior of ['auto', 'smooth']) {
  test(`native keyboard submission during focus scrolling (${behavior})`, async ({ page }) => {
    await page.goto('/proof/browser/signal-dom-host.test.html');
    await page.evaluate(async ({ view, behavior }) => {
      const { ownerFacePointerReachable } = await import('/targets/browser/handbook/owner-face-component.mjs');
      document.documentElement.style.scrollBehavior = behavior;
      const before = document.createElement('div'); before.style.height = '1800px';
      const after = document.createElement('div'); after.style.height = '1800px';
      const element = document.createElement('conduit-owner-face');
      document.body.replaceChildren(before, element, after); globalThis.calls = [];
      element.show({ ...view, show_state: 'available', interactions_admitted: true },
        { invoke: async call => globalThis.calls.push(call) });
      const link = element.shadowRoot.querySelector('link');
      if (!link.sheet) await new Promise(resolve => link.addEventListener('load', resolve, { once: true }));
      element.shadowRoot.querySelector('input').value = 'Keyboard draft';
      const button = element.shadowRoot.querySelector('button');
      button.form.addEventListener('submit', () => {
        const bounds = button.getBoundingClientRect();
        globalThis.guardDiagnostic = { reachable: ownerFacePointerReachable(button),
          top: bounds.top, bottom: bounds.bottom, scrollY,
          hit: document.elementFromPoint(bounds.x + bounds.width / 2, bounds.y + bounds.height / 2)?.tagName };
      }, { capture: true });
      window.scrollTo({ top: 3500, behavior: 'instant' });
    }, { view, behavior });
    await page.getByRole('button', { name: 'Add item', exact: true }).focus();
    await page.keyboard.press('Enter');
    const result = await page.evaluate(() => ({ calls: globalThis.calls.length, diagnostic: globalThis.guardDiagnostic }));
    expect(result, JSON.stringify(result)).toMatchObject({ calls: 1 });
  });
}

for (const change of ['none', 'swapped-name', 'missing-name', 'wrong-caption', 'wrong-subject', 'hidden-subject']) {
  test(`collection actions keep visible and accessible item names aligned (${change})`, async ({page}) => {
    await page.goto('/proof/browser/signal-dom-host.test.html');
    const result = await page.evaluate(async ({base, change}) => {
      await import('/targets/browser/handbook/owner-face-component.mjs');
      const {projectFaceCollections} = await import('/targets/browser/handbook/owner-participation.mjs');
      const {assertOwnerFaceReachability} = await import('/targets/browser/handbook/owner-face-reachability.mjs');
      const items = ['Milk', 'Tea'].map((name, index) => ({
        identity: `item/${index}`, name, role: 'Item', disclosure: 'Primary',
        text: [], properties: [], flags: [{name: 'complete', value: false}],
      }));
      const view = {...base, show_state: 'available', interactions_admitted: true,
        subjects: [{identity: 'list', name: 'Shopping', role: 'Collection', disclosure: 'Primary', text: []},
          ...items, {identity: 'status', role: 'Status', text: ['2 things left · 0 completed']}],
        relationships: [...items.map(item => item.identity), 'status'].map(target => ({source: 'list', target, kind: 'Contains'})),
        actions: items.map((item, index) => ({identity: `complete/${index}`, target: item.identity,
          name: 'Complete', availability: 'available', disclosure: 'CurrentAction', arguments: []}))};
      const element = document.createElement('conduit-owner-face');
      document.body.replaceChildren(element);
      globalThis.calls = [];
      element.show(view, {projectCollections: projectFaceCollections, invoke: async request => globalThis.calls.push(request)});
      const link = element.shadowRoot.querySelector('link');
      if (!link.sheet) await new Promise((resolve, reject) => {
        link.addEventListener('load', resolve, {once:true});
        link.addEventListener('error', reject, {once:true});
      });
      const row = element.shadowRoot.querySelector('.owner-face-items li');
      const button = row.querySelector('button');
      const subject = row.querySelector('.owner-face-item-name');
      if (change === 'swapped-name') button.setAttribute('aria-label', 'Complete Tea');
      if (change === 'missing-name') button.removeAttribute('aria-label');
      if (change === 'wrong-caption') button.textContent = 'Discard';
      if (change === 'wrong-subject') subject.textContent = 'Tea';
      if (change === 'hidden-subject') subject.hidden = true;
      try { assertOwnerFaceReachability(element, view); return 'admitted'; }
      catch (error) { return error.code; }
    }, {base: view, change});
    expect(result).toBe(change === 'none' ? 'admitted' : 'RendererActionInaccessible');
    expect(await page.evaluate(() => globalThis.calls.length)).toBe(0);
    if (change === 'none') {
      await page.keyboard.press('Tab');
      await expect(page.getByRole('button', {name:'Complete Milk', exact:true})).toBeFocused();
      await page.keyboard.press('Enter');
      expect(await page.evaluate(() => globalThis.calls.map(call => call.action.target))).toEqual(['item/0']);
    }
  });
}
