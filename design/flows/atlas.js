const flows = TRUNK_FLOWS;
const groups = [...new Set(flows.map(flow => flow.group))];
const content = document.getElementById('content');
const sidebar = document.querySelector('.sidebar');
const flowById = new Map(flows.map(flow => [flow.id, flow]));
const esc = value => String(value ?? '').replace(/[&<>"']/g,
  char => ({'&':'&amp;', '<':'&lt;', '>':'&gt;', '"':'&quot;', "'":'&#39;'}[char]));
const link = id => '#' + id;
const groupLink = group => '#library/' + encodeURIComponent(group);
const marked = yes => yes ? ' aria-current="page"' : '';
const category = (flow) => /^(text|schematic|conflict|run|retry-run|outputs|reproduce)$/.test(flow.id) ? 'Instrument front end' : flow.id === 'digital' ? 'Counter' : 'Mounting flange';
function showSidebar(project, detail, heading, items, back) {
  sidebar.innerHTML = '<header class="project"><h2>'+esc(project)+'</h2><code>'+esc(detail)+'</code></header>'+
    '<p class="rail-caption">'+esc(heading)+'</p><nav class="rail-list">'+items+'</nav>'+
    (back ? '<a class="library-link" href="#library">← All workflows</a>' : '<div class="remote"><i></i>Offline design preview</div>');
}
function featured(id, name, picture) {
  return '<a class="featured" href="'+link(id)+'"><span class="feature-art lightboard">'+picture+'</span><strong>'+esc(name)+'</strong></a>';
}
function canvas(figure, side, label) {
  return '<canvas role="img" data-figure="'+figure+'" data-side="'+side+'" aria-label="'+esc(label)+'"></canvas>';
}
function showLibrary(selected) {
  showSidebar('Workflow library', flows.length+' desktop flows', 'Categories', ['All workflows',...groups].map((g,i) =>
    '<a href="'+(i ? groupLink(g) : '#library')+'"'+marked(selected === g || (!i && !selected))+'>'+esc(g)+'<small>'+
    (i ? flows.filter(f=>f.group===g).length : flows.length)+'</small></a>').join(''), false);
  content.innerHTML='<header class="content-head"><h1>'+esc(selected || 'Workflow library')+'</h1><input class="library-search" id="search" type="search" placeholder="Search workflows" aria-label="Search workflows"></header>'+
    (!selected ? '<div class="features">'+featured('geometry','Compare CAD','<img src="../desktop/assets/flange-wide-bore.png" alt="Flange with wide bore">')+
    featured('schematic','Compare a schematic',canvas('circuit','new','RC low-pass filter'))+
    featured('curves','Compare results',canvas('curves','new','Load and displacement graph'))+'</div>' : '')+
    '<section id="library-results" aria-live="polite"></section>';
  function filter() {
    const query=document.querySelector('#search').value.trim().toLowerCase();
    const matches=flows.filter(f=>(!selected || selected === f.group) &&
      [f.title,f.goal,f.group,f.command].some(part=>part.toLowerCase().includes(query)));
    document.querySelector('#library-results').innerHTML=groups.map(g=>{
      const items=matches.filter(f=>f.group===g);
      return items.length ? '<section class="library-group">'+(selected?'':'<h2>'+esc(g)+'</h2>')+
        '<div class="link-grid">'+items.map(f=>'<a class="flow-link" href="'+link(f.id)+'">'+esc(f.title)+'<span aria-hidden="true">→</span></a>').join('')+'</div></section>' : '';
    }).join('') || '<p>No matching workflows.</p>';
  }
  document.getElementById('search').addEventListener('input', filter);
  filter();
}
function formField(field) {
  const [label,value,type='text']=field;
  const long = ['Comment','Note'].includes(label);
  const control = long ? '<textarea required>'+esc(value)+'</textarea>' : '<input type="'+esc(type)+'" value="'+esc(value)+'" required autocomplete="off">';
  return '<label class="field-box"><span>'+esc(label)+'</span>'+control+'</label>';
}
function rows(items) {
  return items.length ? '<table class="rows"><tbody>'+items.map(row=>'<tr>'+row.map((cell,i)=>
    i ? '<td>'+esc(cell)+'</td>' : '<th scope="row">'+esc(cell)+'</th>').join('')+'</tr>').join('')+'</tbody></table>' : '';
}
function fields(f) {
  const chooser=f.choice ? '<label class="field-box"><span>'+esc(f.choice[0])+'</span><select id="choice">'+
    f.choice.slice(1).map(opt=>'<option>'+esc(opt)+'</option>').join('')+'</select></label>' : '';
  const thumbnail = f.thumbnail ? '<div class="cad-thumbnail lightboard"><img src="../desktop/assets/flange-wide-bore.png" alt="Flange part preview"></div>' : '';
  return thumbnail+'<div class="form-body">'+f.fields.map(formField).join('')+rows(f.rows)+chooser+
    (f.progress ? '<div class="meter"><progress value="'+f.progress+'" max="100" aria-label="Transferred"></progress><span>'+f.progress+'%</span></div>' : '')+
    (f.confirm ? '<label class="check"><input type="checkbox" required>'+esc(f.confirm)+'</label>' : '')+
    (f.hint ? '<p class="note">'+esc(f.hint)+'</p>' : '')+'</div>';
}
const pairs = {
  'one-sided':['wide-bore','Added in wide-bore','results/bore-sweep.csv'],
  geometry:['wide-bore','Bore diameter · 26 mm → 38 mm','designs/flange.png'],
  circuit:['filter-tune','C1 · 10 nF → 22 nF','designs/filter.cir'],
  timing:['gated-clock','At 35 ns · count 1 → 0','results/counter.vcd'],
  curves:['wide-bore','At 2 kN · 0.12 mm → 0.17 mm','results/load.csv'],
  text:['filter-tune','C1 · 10 nF → 22 nF','designs/filter.cir'],
  conflict:['filter-tune','Both branches modified C1.','designs/filter.cir'],
};
function panelVisual(f) {
  if(f.visual==='terminal') return '<div class="terminal-page"><pre class="transcript"><span class="prompt">PS C:&#92;Work&#92;mounting-flange&gt;</span> trunk status\n## wide-bore\n M designs/flange.step\n\n<span class="prompt">PS&gt;</span> trunk add -- designs/flange.step\n<span class="prompt">PS&gt;</span> trunk diff --staged\n…\n-#24=CIRCLE(… ,13.);\n+#24=CIRCLE(… ,19.);\n\n<span class="prompt">PS&gt;</span> trunk commit --staged -m "Widen bore"</pre></div>';
  const [source,note] = pairs[f.visual];
  function scene(side) {
    const newer=side==='new', branch=newer?source:'main';
    const cv=f.visual;
    let art;
    if(cv==='one-sided') {
      art = newer ? canvas('curves',side,'Source result at 2 kN, displacement 0.17 mm') : '<p class="absent">File absent at this revision</p>';
    } else if(cv==='geometry') {
      art='<img src="../desktop/assets/flange-'+(newer?'wide-bore':'main')+'.png" alt="Flange with '+(newer?'38':'26')+' mm bore">';
    } else if(cv==='text' || cv==='conflict') {
      art='<pre class="netlist">* RC filter\nR1 in out 10k\n<span class="diff">C1 out 0 '+(newer?'22n':cv==='conflict'?'15n':'10n')+'</span>.ac dec 20 10 100k\n.end</pre>';
    } else { art=canvas(cv,side,branch+' · '+note); }
    return '<section class="revision"><h3><i></i>'+esc(branch)+'<small>'+ (newer ? 'a49d8c2' : '7bc2af1')+'</small></h3><div class="board lightboard">'+art+'</div></section>';
  }
  return '<div class="compare-pair">'+scene('base')+scene('new')+'</div><p class="figure-note">'+esc(note)+'</p>'+
    (f.id==='conflict' ? '<div class="form-body"><label class="field-box"><span>Reviewed working file · final C1 line</span><input required value="C1 out 0 22n"></label></div>' : '');
}
function actionMessage(f) {
  const choice=document.getElementById('choice')?.value;
  if (f.id==='switch') return 'Checked out '+choice+'.';
  if (f.id==='stage') return choice==='Both files' ? 'Both files are staged.' : 'Staged '+choice+'.';
  if (f.id==='unstage') return 'Unstaged '+choice+'. Local edits are preserved.';
  if (f.id==='approve') return choice==='Approve' ? 'Approval recorded for these two revisions.' : 'Changes requested on this revision.';
  if (f.id==='members') return 'Invitation prepared for the '+choice.toLowerCase()+' role.';
  return f.outcome;
}
function showFlow(f) {
  const siblings=flows.filter(item=>item.group===f.group);
  const account=f.group===groups[0]&&f.id!=='terminal';
  const project=category(f);
  showSidebar(account?'Eng Academi':project, account?'Account & device':'C:\\Work\\'+project.toLowerCase().replaceAll(' ','-'),
    f.group, siblings.map(item=>'<a href="'+link(item.id)+'"'+marked(item===f)+'>'+esc(item.title)+'</a>').join(''),true);
  sidebar.querySelector('[aria-current]')?.scrollIntoView({block:'nearest'});
  const i=flows.indexOf(f), pair=pairs[f.visual];
  content.innerHTML='<header class="content-head"><div><div class="context"><a href="#library">Workflows</a><span aria-hidden="true">/</span><a href="'+groupLink(f.group)+'">'+esc(f.group)+'</a></div><h1>'+esc(f.title)+'</h1></div></header>'+
    '<form class="'+(pair?'':'stage')+'" id="flow-form"><section class="panel"><header class="panel-title"><h2>'+esc(f.panel)+'</h2>'+
    (pair?'<small>'+esc(pair[2])+'</small>':'')+'</header>'+
    (f.visual ? panelVisual(f) : fields(f))+
    '<footer class="flow-actions"><button type="submit" class="primary">'+esc(f.action)+' →</button></footer></section></form>'+
    '<div id="result" aria-live="polite"></div><details class="terminal-help"><summary>'+(/website/i.test(f.command)?'Website action':'Terminal equivalent')+
    '</summary><code>'+esc(f.command)+'</code></details>'+
    '<footer class="flow-bottom"><span>Mockup · '+esc(f.status)+'</span><nav class="pager" aria-label="Browse workflows">'+
    (i>0?'<a href="'+link(flows[i-1].id)+'">← Previous</a>':'')+
    (i+1<flows.length?'<a href="'+link(flows[i+1].id)+'">Next →</a>':'')+'</nav></footer>';
  document.getElementById('flow-form').addEventListener('submit', event=>{
    event.preventDefault();
    const result=document.getElementById('result');
    if(f.id==='artifact-store' && document.getElementById('choice').selectedIndex===1){
      result.innerHTML='<div class="success limit"><strong>348 MiB required. Choose a store with enough capacity.</strong></div>';
      result.scrollIntoView({block:'nearest'});
      return;
    }
    result.innerHTML='<div class="success"><strong>'+esc(actionMessage(f))+'</strong>'+
      (f.next?'<a href="'+link(f.next)+'">'+esc(flowById.get(f.next).title)+' →</a>':'')+'</div>';
    if (f.progress){const progress=content.querySelector('progress');progress.value=100;progress.nextElementSibling.textContent='100%';}
    result.scrollIntoView({block:'nearest'});
  });
}
function route() {
  const hash=location.hash.slice(1);
  const flow=flowById.get(hash);
  if(flow) showFlow(flow);
  else {
    let group='';
    try { group=decodeURIComponent(hash.split('/')[1] || ''); } catch { group=''; }
    showLibrary(groups.includes(group)?group:'');
  }
  content.scrollTop=0;
  document.title=(flow?.title || 'Workflow library')+' · Trunk';
  paintFigures();
}
window.addEventListener('hashchange',route);
window.addEventListener('resize',paintFigures);
route();
document.fonts.ready.then(paintFigures);
