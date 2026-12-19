using System;

namespace Lexift.Lifecycle
{
    public static class CounterTests
    {
        public static void Check()
        {
            var first = new GpuCounters.Reading { CommittedBytes = 1024 };
            if (GpuCounters.WithRetry(() => first) != first || first.RetriedStatus != null)
                throw new Exception("Unnecessary retry");
            foreach (uint code in new uint[] { GpuCounters.InvalidData, 0x800007d2 })
            {
                int attempts = 0;
                var result = GpuCounters.WithRetry(() => ++attempts == 1
                    ? throw new GpuCounters.CounterFailure(code)
                    : new GpuCounters.Reading { CommittedBytes = 4096 });
                if (attempts != 2 || result.CommittedBytes != 4096 || result.DedicatedBytes != null ||
                    result.RetriedStatus != $"0x{code:x8}") throw new Exception("Incomplete retry");
            }
            ExpectFailure(GpuCounters.InvalidData, 2);
            ExpectFailure(0xc0000bb9, 1);
        }

        private static void ExpectFailure(uint code, int expected)
        {
            int attempts = 0;
            try
            {
                GpuCounters.WithRetry(() => { ++attempts; throw new GpuCounters.CounterFailure(code); });
            }
            catch (GpuCounters.CounterFailure failure) when (failure.Status == code && attempts == expected)
            {
                return;
            }
            throw new Exception("Missing counter failure");
        }
    }
}
