<?php

// Black-box tests of the pinned package's public API. Only case results are exported.
declare(strict_types=1);

use Composer\InstalledVersions;
use Illuminate\Config\Repository;
use Illuminate\Filesystem\Filesystem;
use Illuminate\Foundation\Application;
use Illuminate\Support\Facades\Facade;
use Illuminate\Support\ServiceProvider;
use Mews\Purifier\Casts\CleanHtml;
use Mews\Purifier\Casts\CleanHtmlInput;
use Mews\Purifier\Casts\CleanHtmlOutput;
use Mews\Purifier\Facades\Purifier as PurifierFacade;
use Mews\Purifier\Purifier;
use Mews\Purifier\PurifierServiceProvider;

require __DIR__ . '/vendor/autoload.php';

error_reporting(E_ALL);
set_error_handler(static function (int $severity, string $message, string $file, int $line): bool {
    if (($severity & error_reporting()) !== 0) {
        throw new ErrorException($message, 0, $severity, $file, $line);
    }
    return true;
});
date_default_timezone_set('UTC');
setlocale(LC_ALL, 'C');

$conformance = dirname(__DIR__);
$cacheRoot = $argv[1];
$versions = [];
foreach (['mews/purifier', 'ezyang/htmlpurifier', 'laravel/framework'] as $name) {
    $versions[$name] = InstalledVersions::getPrettyVersion($name);
}
ksort($versions);

$generated = [];
$ids = [];
foreach (glob("$conformance/cases/*.json") as $file) {
    $group = basename($file, '.json');
    $document = json_decode(file_get_contents($file), true, flags: JSON_THROW_ON_ERROR);
    $out = [];
    foreach ($document['cases'] as $case) {
        $id = $case['id'];
        if (!preg_match('/^[a-z][a-z0-9-]*$/D', $id) || isset($ids[$id])) {
            throw new InvalidArgumentException("Invalid or duplicate case ID: $id");
        }
        $ids[$id] = true;
        try {
            $out[] = ['id' => $id, 'out' => observe($case, "$cacheRoot/$id")];
        } catch (Throwable $e) {
            throw new RuntimeException("Unexpected oracle failure in $group/$id", 0, $e);
        }
    }
    $generated[$group] = json_encode([
        'format_version' => 1,
        'generated_by' => [
            'generator' => 'conformance/php/generate.php',
            'php' => PHP_VERSION,
            'packages' => $versions,
        ],
        'group' => $group,
        'cases' => $out,
    ], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR) . "\n";
}

foreach ($generated as $group => $json) {
    $path = "$conformance/fixtures/$group.json";
    if (file_put_contents($path, $json) !== strlen($json)) {
        throw new RuntimeException("Incomplete fixture: $path");
    }
}
foreach (glob("$conformance/fixtures/*.json") as $file) {
    if (!isset($generated[basename($file, '.json')])) {
        unlink($file);
    }
}

function observe(array $case, string $cache): mixed
{
    if ($case['op'] === 'missing_config') {
        try {
            new Purifier(new Filesystem(), new Repository());
        } catch (Exception $e) {
            if ($e::class === Exception::class && $e->getMessage() === 'Configuration parameters not loaded!') {
                return ['error' => 'missing_config'];
            }
            throw $e;
        }
        throw new LogicException('Expected missing configuration to fail');
    }

    $app = new Application(dirname($cache));
    $app->instance('files', new Filesystem());
    $app->instance('config', new Repository());
    Facade::clearResolvedInstances();
    Facade::setFacadeApplication($app);
    $provider = $app->register(PurifierServiceProvider::class);

    $config = $app['config'];
    $config->set('purifier.cachePath', $cache);
    foreach ($case['app_config'] ?? [] as $key => $value) {
        $config->set("purifier.$key", $value);
    }
    $cleaner = $app->make('purifier');
    $policy = $case['policy'] ?? null;

    return match ($case['op']) {
        'clean' => $cleaner->clean($case['input'], $policy),
        'clean_bytes' => ['hex' => bin2hex($cleaner->clean(hex2bin($case['hex']), $policy))],
        'helper' => clean($case['input'], $policy),
        'facade' => PurifierFacade::clean($case['input'], $policy),
        'instance' => [
            'same_instance' => $cleaner->getInstance() === $cleaner->getInstance(),
            'cleaned' => $cleaner->getInstance()->purify($case['input']),
        ],
        'provider' => observeProvider($app, $provider),
        'sequence' => array_map(
            static fn (array $step) => $cleaner->clean($step['input'], $step['policy'] ?? null),
            $case['steps'],
        ),
        'hook' => observeHook($cleaner, $case['input'], $policy, $case['hook_settings']),
        'cast' => observeCast($case, $policy),
        default => throw new InvalidArgumentException("Unknown operation {$case['op']}"),
    };
}

function observeProvider(Application $app, PurifierServiceProvider $provider): array
{
    $provider->boot();
    $service = $app->make('purifier');
    $published = ServiceProvider::pathsToPublish(PurifierServiceProvider::class);
    return [
        'provides' => $provider->provides(),
        'singleton' => $service === $app->make('purifier'),
        'class_alias' => $service === $app->make(Purifier::class),
        'publishes_config' => in_array($app->configPath('purifier.php'), $published, true),
        'cache_directory' => is_dir($app['config']->get('purifier.cachePath')),
        'effective_mode' => sprintf('%04o', fileperms($app['config']->get('purifier.cachePath')) & 0777),
    ];
}

function observeHook(Purifier $cleaner, mixed $input, mixed $policy, array $settings): array
{
    $calls = 0;
    $output = $cleaner->clean($input, $policy, function ($config) use ($settings, &$calls): void {
        ++$calls;
        foreach ($settings as $key => $value) {
            $config->set($key, $value);
        }
    });
    return ['calls' => $calls, 'cleaned' => $output];
}

function observeCast(array $case, mixed $policy): mixed
{
    $cast = match ($case['cast']) {
        'both' => new CleanHtml($policy),
        'input' => new CleanHtmlInput($policy),
        'output' => new CleanHtmlOutput($policy),
    };
    $output = match ($case['direction']) {
        'get' => $cast->get(null, 'body', $case['input'], []),
        'set' => $cast->set(null, 'body', $case['input'], []),
    };
    return !empty($case['compare_input']) ? ['unchanged' => $output === $case['input']] : $output;
}
