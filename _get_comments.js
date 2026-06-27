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
  // PR 详情
  const pr = await apiGet('/api/v5/repos/atomgit_atomcode/atomcode/pulls/385');
  console.log('PR Status:', pr.status);
  try {
    const j = JSON.parse(pr.data);
    console.log('State:', j.state, 'Mergeable:', j.mergeable);
    console.log('Title:', j.title);
  } catch(e) { console.log('PR raw:', pr.data.slice(0, 300)); }

  // PR 评论
  const comments = await apiGet('/api/v5/repos/atomgit_atomcode/atomcode/pulls/385/comments');
  console.log('\nComments Status:', comments.status);
  try {
    const arr = JSON.parse(comments.data);
    console.log('Comment count:', arr.length);
    arr.forEach((c, i) => {
      console.log(`\n--- Comment ${i + 1} by ${c.user?.login || 'unknown'} ---`);
      console.log(c.body);
    });
  } catch(e) { console.log('Comments raw:', comments.data.slice(0, 1000)); }

  // Review comments (inline)
  const reviews = await apiGet('/api/v5/repos/atomgit_atomcode/atomcode/pulls/385/reviews');
  console.log('\nReviews Status:', reviews.status);
  try {
    const arr = JSON.parse(reviews.data);
    console.log('Review count:', arr.length);
    arr.forEach((r, i) => {
      console.log(`\n--- Review ${i + 1} by ${r.user?.login || 'unknown'} state=${r.state} ---`);
      console.log(r.body || '(no body)');
    });
  } catch(e) { console.log('Reviews raw:', reviews.data.slice(0, 500)); }

  // Issue comments (PR is also an issue)
  const issueComments = await apiGet('/api/v5/repos/atomgit_atomcode/atomcode/issues/385/comments');
  console.log('\nIssue Comments Status:', issueComments.status);
  try {
    const arr = JSON.parse(issueComments.data);
    console.log('Issue comment count:', arr.length);
    arr.forEach((c, i) => {
      console.log(`\n--- Issue Comment ${i + 1} by ${c.user?.login || 'unknown'} ---`);
      console.log(c.body);
    });
  } catch(e) { console.log('Issue comments raw:', issueComments.data.slice(0, 1000)); }
})();
