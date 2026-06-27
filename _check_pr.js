const https = require('https');
const token = 'FkfndzQm_YYjgQmYXgATpMhQ';

function apiGet(path) {
  return new Promise((resolve) => {
    const req = https.request({
      hostname: 'api.gitcode.com',
      path, method: 'GET',
      headers: { 'Authorization': 'Bearer ' + token, 'X-Api-Version': '2023-02-21' },
    }, (res) => {
      let data = '';
      res.on('data', chunk => data += chunk);
      res.on('end', () => resolve({ status: res.statusCode, data }));
    });
    req.on('error', e => resolve({ status: 0, data: e.message }));
    req.end();
  });
}

(async () => {
  // PR 状态
  const pr = await apiGet('/api/v5/repos/atomgit_atomcode/atomcode/pulls/385');
  try {
    const j = JSON.parse(pr.data);
    console.log('PR #385 状态:', j.state);
    console.log('可合并:', j.mergeable);
    console.log('标题:', j.title);
    console.log('更新时间:', j.updated_at);
    console.log('URL:', j.html_url);
  } catch(e) { console.log('PR raw:', pr.data.slice(0, 500)); }

  // 最新评论
  const comments = await apiGet('/api/v5/repos/atomgit_atomcode/atomcode/issues/385/comments');
  try {
    const arr = JSON.parse(comments.data);
    console.log('\n评论数:', arr.length);
    arr.slice(-5).forEach((c, i) => {
      console.log(`\n--- 评论 ${arr.length - 4 + i} by ${c.user?.login || '?'} @${c.created_at} ---`);
      console.log(c.body?.slice(0, 500));
    });
  } catch(e) { console.log('Comments raw:', comments.data.slice(0, 500)); }

  // Review comments
  const reviews = await apiGet('/api/v5/repos/atomgit_atomcode/atomcode/pulls/385/comments');
  try {
    const arr = JSON.parse(reviews.data);
    if (arr.length > 0) {
      console.log('\nReview comments:', arr.length);
      arr.slice(-3).forEach((c, i) => {
        console.log(`\n--- Review ${i+1} by ${c.user?.login || '?'} ---`);
        console.log(c.body?.slice(0, 500));
      });
    }
  } catch(e) {}

  // CI/检查状态
  const checks = await apiGet('/api/v5/repos/atomgit_atomcode/atomcode/commits/' + encodeURIComponent('fix/cumulative-spinner-timer') + '/status');
  try {
    const j = JSON.parse(checks.data);
    console.log('\nCI 状态:', j.state || 'unknown');
    if (j.statuses) j.statuses.forEach(s => console.log('  -', s.context, ':', s.state, s.description?.slice(0,80)));
  } catch(e) { console.log('CI raw:', checks.data.slice(0, 300)); }
})();
