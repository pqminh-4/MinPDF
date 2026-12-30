(function () {
  try {
    var saved = window.localStorage.getItem('minpdf-ui-theme');
    var theme = saved === 'light' ? 'light' : 'dark';
    var root = document.documentElement;
    root.setAttribute('data-theme', theme);
    root.classList.toggle('dark', theme === 'dark');
    root.style.backgroundColor = theme === 'light' ? '#f7f4ee' : '#141210';
    var meta = document.querySelector('meta[name="theme-color"]');
    if (meta) {
      meta.setAttribute('content', theme === 'light' ? '#faf6ef' : '#151311');
    }
  } catch (e) {
    // Fallback to dark theme if storage is unavailable
  }
})();
