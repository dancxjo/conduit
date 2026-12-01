#include <inttypes.h>
#include <mach/mach.h>
#include <mach/mach_vm.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <unistd.h>

int measure_stack(void) {
    unsigned failures = 0;
    const uint64_t top = (uintptr_t)pthread_get_stackaddr_np(pthread_self());
    const size_t stack = pthread_get_stacksize_np(pthread_self());
    const long page = sysconf(_SC_PAGESIZE);
    if (page <= 0 || stack == 0 || top < stack || top - stack < (uint64_t)page) {
        return 1;
    }
    const uint64_t low = top - stack;
    const uint64_t probes[] = {low - 1, low, top - 1, top};
    printf("usable_stack=%zu page=%ld\n", stack, page);
    for (size_t i = 0; i < sizeof(probes) / sizeof(probes[0]); i++) {
        mach_vm_address_t region = probes[i];
        mach_vm_size_t bytes = 0;
        vm_region_basic_info_data_64_t info = {0};
        mach_msg_type_number_t count = VM_REGION_BASIC_INFO_COUNT_64;
        mach_port_t object = MACH_PORT_NULL;
        kern_return_t result = mach_vm_region(mach_task_self(), &region, &bytes,
            VM_REGION_BASIC_INFO_64, (vm_region_info_t)&info, &count, &object);
        if (MACH_PORT_VALID(object)) {
            mach_port_deallocate(mach_task_self(), object);
        }
        if (result != KERN_SUCCESS || region > probes[i] || probes[i] - region >= bytes) {
            printf("probe=%zu missing kern=%d\n", i, result);
            if (i < 3) failures++;
            continue;
        }
        printf("probe=%zu mapping_bytes=%" PRIu64 " protection=%d\n",
            i, (uint64_t)bytes, info.protection);
        if (i == 0 && (info.protection != VM_PROT_NONE || bytes != low - region)) failures++;
        if ((i == 1 || i == 2) && !(info.protection & VM_PROT_WRITE)) failures++;
    }
    return failures != 0;
}
