<!-- What a phone sees that has joined the machine's own network. Works before anything else has loaded. -->
<script lang="ts">
  import Wifi from '../lib/ui/Wifi.svelte';
</script>

<div class="page">
  <h1>Put the machine on your Wi-Fi</h1>
  <div class="part"><Wifi brief /></div>
  <p class="muted">You can also use the machine right here, without any other network: <a href="#/machine">open its page</a>.</p>
</div>

<style>
  .part {
    max-width: 640px;
  }
</style>
